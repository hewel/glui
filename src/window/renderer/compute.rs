//! Execute Vello's own low-level recordings. Its high-level renderer allocates
//! the Paris test scene's scratch budget unconditionally, without checking for
//! overflow. Let the shaders gate fine rasterization and check before present.
mod pipelines;
mod scratch;
#[cfg(test)]
mod tests;

use std::{collections::HashMap, sync::mpsc, time::Duration};

use anyhow::{Context, Result, bail, ensure};
use smallvec::SmallVec;
use vello::low_level::vello_encoding::{BumpAllocators, ConfigUniform, Resolver};
use vello::low_level::{BufferProxy, Command, FullShaders, ImageProxy, Render, ResourceProxy};
use vello::wgpu::{self, Buffer, BufferUsages, CommandEncoder, Device, Queue, TextureView};
use vello::{RenderParams, Scene};

use pipelines::Pipeline;
use scratch::Scratch;

pub(super) struct SceneRenderer {
    shaders: FullShaders,
    pipelines: Vec<Pipeline>,
    resolver: Resolver,
    atlas: Option<ImageProxy>,
    textures: HashMap<vello::low_level::ResourceId, TextureView>,
    empty: TextureView,
    buffers: Buffers,
    readback: Buffer,
    map_tx: mpsc::SyncSender<Result<(), wgpu::BufferAsyncError>>,
    map_rx: mpsc::Receiver<Result<(), wgpu::BufferAsyncError>>,
}

// Each role occurs at most once in a Vello recording. Replacing its allocation
// on growth avoids keeping every previous size class in a pool after a resize.
struct Buffers {
    slots: HashMap<&'static str, Buffer>,
    scratch: Scratch,
    limit: u64,
}

impl Buffers {
    fn bind(&mut self, device: &Device, proxy: BufferProxy) -> Result<&Buffer> {
        let size = self.scratch.bytes(proxy.name, proxy.size);
        // Whole uploads already initialize their buffers. Round GPU-written
        // storage to a vector boundary so first-use clears need no odd tail.
        let size = match proxy.name {
            "vello.scene" | "vello.mask_lut" | "vello.config" => size,
            _ => size.next_multiple_of(16),
        };
        ensure!(
            size <= self.limit,
            "{} needs {size} bytes, limit {}",
            proxy.name,
            self.limit
        );
        let slot = self.slots.entry(proxy.name);
        let create = || {
            let usage = match proxy.name {
                "vello.config" => BufferUsages::UNIFORM | BufferUsages::COPY_DST,
                "vello.indirect_count" => BufferUsages::STORAGE | BufferUsages::INDIRECT,
                "vello.bump_buf" => {
                    BufferUsages::STORAGE | BufferUsages::COPY_SRC | BufferUsages::COPY_DST
                }
                _ => BufferUsages::STORAGE | BufferUsages::COPY_DST,
            };
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(proxy.name),
                size,
                usage,
                mapped_at_creation: false,
            })
        };
        let buffer = slot.or_insert_with(create);
        if buffer.size() < size {
            *buffer = create();
        }
        Ok(buffer)
    }
}

impl SceneRenderer {
    pub(super) fn new(device: &Device) -> Result<Self> {
        let (shaders, pipelines) = pipelines::build(device)?;
        // Vello binds both samplers even when the scene has no gradients
        // or images. Don't allocate an empty 1024² atlas for glyph runs.
        let empty = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("Vello unused sampler"),
                size: wgpu::Extent3d::default(),
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&Default::default());
        let limits = device.limits();
        // Only one readback is in flight, including across overflow retries.
        let (map_tx, map_rx) = mpsc::sync_channel(1);
        Ok(Self {
            map_tx,
            map_rx,
            shaders,
            pipelines,
            resolver: Resolver::new(),
            atlas: None,
            textures: HashMap::new(),
            empty,
            buffers: Buffers {
                slots: HashMap::new(),
                scratch: Scratch::default(),
                limit: limits
                    .max_storage_buffer_binding_size
                    .min(limits.max_buffer_size),
            },
            readback: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Vello allocation counters"),
                size: size_of::<BumpAllocators>() as u64,
                usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
        })
    }

    pub(super) fn render(
        &mut self,
        device: &Device,
        queue: &Queue,
        scene: &Scene,
        target: &TextureView,
        params: &RenderParams,
        mut finish: impl FnMut(&mut CommandEncoder),
    ) -> Result<()> {
        // Vello subtracts the static draw-info prefix from 2^18 words while
        // constructing its original config, before we can replace the budget.
        // Each DrawTag encodes its info size in four bits.
        let tags = &scene.encoding().draw_tags;
        if tags.len() > (1 << 18) / 15 {
            ensure!(
                tags.iter()
                    .map(|tag| u64::from(tag.info_size()))
                    .sum::<u64>()
                    <= 1 << 18,
                "scene exceeds Vello's draw-info limit"
            );
        }
        let mut render = Render::new();
        // Copy just the counters ourselves, without Vello's debug-layer downloads.
        let mut recording = render.render_encoding_coarse(
            scene.encoding(),
            &mut self.resolver,
            &self.shaders,
            &mut self.atlas,
            params,
            false,
        );
        let output = render.out_image();
        let bump = render.bump_buf();
        render.record_fine(&self.shaders, &mut recording);
        let mut uniform = None;
        for command in &recording.commands {
            match command {
                Command::UploadUniform(proxy, data) => {
                    let mut config = bytemuck::try_pod_read_unaligned::<ConfigUniform>(data)
                        .map_err(|_| anyhow::anyhow!("invalid Vello config"))?;
                    self.buffers.scratch.prepare(&mut config);
                    uniform = Some((*proxy, config));
                }
                Command::WriteImage(proxy, [x, y], image) => {
                    let texture = self.texture(device, *proxy);
                    upload(
                        queue,
                        texture,
                        *x,
                        *y,
                        image.width,
                        image.height,
                        image.data.data(),
                    );
                }
                Command::UploadImage(proxy, data) => {
                    let texture = self.texture(device, *proxy);
                    upload(queue, texture, 0, 0, proxy.width, proxy.height, data);
                }
                Command::Upload(proxy, data) => {
                    queue.write_buffer(self.buffers.bind(device, *proxy)?, 0, data);
                }
                _ => {}
            }
        }
        let (uniform, mut config) = uniform.context("missing Vello config")?;
        // Failure of one stage can mask later overflows. Each rerun must grow
        // at least one binding. There are five dependent allocation stages.
        for _ in 0..=5 {
            queue.write_buffer(
                self.buffers.bind(device, uniform)?,
                0,
                bytemuck::bytes_of(&config),
            );
            // Vello's path_tiling_setup writes ~0u to ptcl[0] on overflow,
            // which makes fine return without accessing any incomplete lists.
            // The surface stays unpresented until the counters pass validation.
            let mut encoder = device.create_command_encoder(&Default::default());
            self.dispatch(device, &mut encoder, &recording.commands, output, target)?;
            finish(&mut encoder);
            let counters = self.buffers.bind(device, bump)?;
            encoder.copy_buffer_to_buffer(counters, 0, &self.readback, 0, self.readback.size());
            let submission = queue.submit([encoder.finish()]);
            let used = self.counters(device, submission)?;
            if self.buffers.scratch.retry(&mut config, used)? {
                continue;
            }
            // The atlas is persistent. Gradient ramps belong to this frame.
            self.textures
                .retain(|id, _| self.atlas.is_some_and(|atlas| atlas.id == *id));
            return Ok(());
        }
        bail!("Vello scratch usage did not converge")
    }

    fn counters(
        &self,
        device: &Device,
        submission: wgpu::SubmissionIndex,
    ) -> Result<BumpAllocators> {
        let tx = self.map_tx.clone();
        self.readback
            .map_async(wgpu::MapMode::Read, .., move |status| {
                let _ = tx.send(status);
            });
        device.poll(wgpu::PollType::Wait {
            submission_index: Some(submission),
            timeout: Some(Duration::from_secs(2)),
        })?;
        self.map_rx.try_recv()??;
        let counters = bytemuck::pod_read_unaligned(&self.readback.get_mapped_range(..)?);
        self.readback.unmap();
        Ok(counters)
    }

    fn texture(&mut self, device: &Device, proxy: ImageProxy) -> &TextureView {
        self.textures.entry(proxy.id).or_insert_with(|| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some("Vello sampled image"),
                    size: wgpu::Extent3d {
                        width: proxy.width,
                        height: proxy.height,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: proxy.format.to_wgpu(),
                    usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        })
    }

    fn dispatch(
        &mut self,
        device: &Device,
        encoder: &mut CommandEncoder,
        commands: &[Command],
        output: ImageProxy,
        target: &TextureView,
    ) -> Result<()> {
        // wgpu tracks compute usages per dispatch. Only a transfer needs a
        // pass boundary, not every transition between Vello kernels.
        let mut pass = encoder.begin_compute_pass(&Default::default());
        for command in commands {
            let (id, resources) = match command {
                Command::Clear(proxy, offset, size) => {
                    drop(pass);
                    encoder.clear_buffer(self.buffers.bind(device, *proxy)?, *offset, *size);
                    pass = encoder.begin_compute_pass(&Default::default());
                    continue;
                }
                Command::Dispatch(id, _, resources)
                | Command::DispatchIndirect(id, _, _, resources) => (id, resources),
                Command::Download(_) => bail!("unexpected Vello download"),
                Command::Upload(..)
                | Command::UploadUniform(..)
                | Command::WriteImage(..)
                | Command::UploadImage(..)
                | Command::FreeImage(_)
                | Command::FreeBuffer(_) => continue,
            };
            // Materialize all resources before borrowing any of them for the bind group.
            for resource in resources {
                match *resource {
                    ResourceProxy::Buffer(proxy) => {
                        self.buffers.bind(device, proxy)?;
                    }
                    ResourceProxy::Image(_) => {}
                    ResourceProxy::BufferRange { .. } => bail!("unexpected Vello buffer range"),
                }
            }
            let pipeline = &self.pipelines[id.0];
            let entries: SmallVec<[_; 9]> = resources
                .iter()
                .enumerate()
                .map(|(binding, resource)| {
                    let resource = match *resource {
                        ResourceProxy::Buffer(proxy) => {
                            self.buffers.slots[proxy.name].as_entire_binding()
                        }
                        ResourceProxy::Image(proxy) => {
                            wgpu::BindingResource::TextureView(if proxy.id == output.id {
                                target
                            } else {
                                self.textures.get(&proxy.id).unwrap_or(&self.empty)
                            })
                        }
                        ResourceProxy::BufferRange { .. } => unreachable!(),
                    };
                    wgpu::BindGroupEntry {
                        binding: binding as u32,
                        resource,
                    }
                })
                .collect();
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &pipeline.layout,
                entries: &entries,
            });
            pass.set_pipeline(&pipeline.compute);
            pass.set_bind_group(0, &group, &[]);
            match command {
                Command::Dispatch(_, (x, y, z), _) => pass.dispatch_workgroups(*x, *y, *z),
                Command::DispatchIndirect(_, proxy, offset, _) => {
                    pass.dispatch_workgroups_indirect(&self.buffers.slots[proxy.name], *offset);
                }
                _ => unreachable!(),
            }
        }
        Ok(())
    }
}

fn upload(queue: &Queue, view: &TextureView, x: u32, y: u32, width: u32, height: u32, data: &[u8]) {
    let mut dst = view.texture().as_image_copy();
    dst.origin = wgpu::Origin3d { x, y, z: 0 };
    queue.write_texture(
        dst,
        data,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(width * 4),
            rows_per_image: None,
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
}
