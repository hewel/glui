use anyrender_vello::wgpu::*;
use bytemuck::cast_slice;
use peniko::Color;

use super::{
    PaintList,
    batch::{Batches, Instance, Resources, Shape},
    textures::Gpu,
};

pub(super) struct Pipeline {
    pipeline: RenderPipeline,
    viewport: Buffer,
    layer: RenderPipeline,
    layout: BindGroupLayout,
    sampler: Sampler,
    fallback: Option<BindGroup>,
    frame: u64,
    pub resources: Resources,
    instances: Buffer,
    clips: Buffer,
    bindings: BindGroup,
}

fn storage(device: &Device, size: u64) -> Buffer {
    device.create_buffer(&BufferDescriptor {
        label: Some("gui storage"),
        size,
        usage: BufferUsages::STORAGE | BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn upload(device: &Device, queue: &Queue, buffer: &mut Buffer, data: &[u8]) -> bool {
    if data.is_empty() {
        return false;
    }
    let size = data.len() as u64;
    let grow = size > buffer.size();
    if grow {
        let limit = u64::from(device.limits().max_storage_buffer_binding_size);
        *buffer = storage(device, (size + size / 4).min(limit));
    }
    queue.write_buffer(buffer, 0, data);
    grow
}

fn bindings(
    device: &Device,
    pipeline: &RenderPipeline,
    viewport: &Buffer,
    instances: &Buffer,
    clips: &Buffer,
) -> BindGroup {
    device.create_bind_group(&BindGroupDescriptor {
        label: Some("gui geometry"),
        layout: &pipeline.get_bind_group_layout(0),
        entries: &[
            BindGroupEntry {
                binding: 0,
                resource: viewport.as_entire_binding(),
            },
            BindGroupEntry {
                binding: 1,
                resource: instances.as_entire_binding(),
            },
            BindGroupEntry {
                binding: 2,
                resource: clips.as_entire_binding(),
            },
        ],
    })
}

impl Pipeline {
    pub fn new(device: &Device, format: TextureFormat) -> Self {
        let shader = device.create_shader_module(include_wgsl!("shader.wgsl"));
        let storage_layout = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("gui storage"),
            entries: &[0, 1, 2].map(|binding| BindGroupLayoutEntry {
                binding,
                visibility: ShaderStages::VERTEX_FRAGMENT,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }),
        });
        let layout = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("gui texture"),
            entries: &[
                BindGroupLayoutEntry {
                    binding: 0,
                    visibility: ShaderStages::FRAGMENT,
                    ty: BindingType::Texture {
                        sample_type: TextureSampleType::Float { filterable: true },
                        view_dimension: TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                BindGroupLayoutEntry {
                    binding: 1,
                    visibility: ShaderStages::FRAGMENT,
                    ty: BindingType::Sampler(SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let sampler = device.create_sampler(&SamplerDescriptor {
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            ..Default::default()
        });
        let shared = device.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("gui"),
            bind_group_layouts: &[Some(&storage_layout), Some(&layout)],
            immediate_size: 0,
        });
        let make = |format| {
            device.create_render_pipeline(&RenderPipelineDescriptor {
                label: Some("gui"),
                layout: Some(&shared),
                vertex: VertexState {
                    module: &shader,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(FragmentState {
                    module: &shader,
                    entry_point: Some("fs"),
                    compilation_options: Default::default(),
                    targets: &[Some(ColorTargetState {
                        format,
                        blend: Some(BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                        write_mask: ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let pipeline = make(format);
        let layer = if format == TextureFormat::Rgba8Unorm {
            pipeline.clone()
        } else {
            make(TextureFormat::Rgba8Unorm)
        };
        let viewport = storage(device, 128);
        let instances = storage(device, 64 * size_of::<Instance>() as u64);
        let clips = storage(device, 8 * size_of::<Shape>() as u64);
        let bindings = bindings(device, &pipeline, &viewport, &instances, &clips);
        Self {
            pipeline,
            viewport,
            layer,
            layout,
            sampler,
            fallback: None,
            frame: 0,
            resources: Resources::default(),
            instances,
            clips,
            bindings,
        }
    }

    pub fn prepare(
        &mut self,
        device: &Device,
        queue: &Queue,
        batches: &mut Batches,
        list: &mut PaintList,
        size: (u32, u32),
    ) {
        self.frame += 1;
        let gpu = Gpu {
            device,
            queue,
            layout: &self.layout,
            sampler: &self.sampler,
            frame: self.frame,
        };
        self.fallback.get_or_insert_with(|| {
            gpu.surface(1, 1, TextureFormat::R8Unorm, TextureUsages::COPY_DST)
                .binding
        });
        batches.lower(&gpu, &mut self.resources, list, size);
    }

    pub fn encode(
        &mut self,
        device: &Device,
        queue: &Queue,
        target: &TextureView,
        clear: Color,
        batches: &Batches,
    ) -> CommandEncoder {
        let views_resized = upload(
            device,
            queue,
            &mut self.viewport,
            cast_slice(&batches.views),
        );
        let resized = upload(
            device,
            queue,
            &mut self.instances,
            cast_slice(&batches.instances),
        );
        let clips_resized = upload(device, queue, &mut self.clips, cast_slice(&batches.clips));
        if resized || clips_resized || views_resized {
            self.bindings = bindings(
                device,
                &self.pipeline,
                &self.viewport,
                &self.instances,
                &self.clips,
            );
        }
        let [r, g, b, a] = clear.components.map(f64::from);
        let mut encoder = device.create_command_encoder(&Default::default());
        let mut root_clear = Some(anyrender_vello::wgpu::Color {
            r: r * a,
            g: g * a,
            b: b * a,
            a,
        });
        let mut draws = batches.draws.as_slice();
        let mut copied = 0;
        while !draws.is_empty() || root_clear.is_some() {
            let index = draws.first().map_or(0, |d| d.target);
            let [ox, oy, ..] = batches.views[index];
            let copies = draws.first().map_or(copied, |d| d.copies);
            for copy in &batches.copies[copied..copies] {
                copy.encode(&mut encoder);
            }
            copied = copies;
            let (view, pipeline, clear) = if index == 0 {
                (target, &self.pipeline, root_clear.take())
            } else {
                let surface = self.resources.layers.get(batches.depths[index]);
                (
                    &surface.view,
                    &self.layer,
                    draws[0]
                        .range
                        .is_empty()
                        .then_some(anyrender_vello::wgpu::Color::TRANSPARENT),
                )
            };
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some("gui"),
                color_attachments: &[Some(RenderPassColorAttachment {
                    view,
                    resolve_target: None,
                    depth_slice: None,
                    ops: Operations {
                        load: clear.map_or(LoadOp::Load, LoadOp::Clear),
                        store: StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &self.bindings, &[]);
            let base = index as u32 * 6;
            while let Some((draw, rest)) = draws.split_first() {
                if draw.target != index || draw.copies != copied {
                    break;
                }
                draws = rest;
                if draw.range.is_empty() {
                    continue;
                }
                pass.set_bind_group(1, draw.texture.as_ref().or(self.fallback.as_ref()), &[]);
                let [x, y, w, h] = draw.scissor;
                pass.set_scissor_rect(x - ox as u32, y - oy as u32, w, h);
                pass.draw(base..base + 6, draw.range.clone());
            }
        }
        for copy in &batches.copies[copied..] {
            copy.encode(&mut encoder);
        }
        encoder
    }
}
