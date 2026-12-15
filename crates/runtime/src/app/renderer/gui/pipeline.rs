use anyrender_vello::wgpu::*;
use bytemuck::cast_slice;
use peniko::Color;

use super::batch::{Batches, Instance, Shape};

pub(super) struct Pipeline {
    pipeline: RenderPipeline,
    viewport: Buffer,
    size: (u32, u32),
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
        let pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("gui geometry"),
            layout: None,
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
        });
        let viewport = device.create_buffer(&BufferDescriptor {
            label: Some("gui viewport"),
            size: 8,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let instances = storage(device, 64 * size_of::<Instance>() as u64);
        let clips = storage(device, 8 * size_of::<Shape>() as u64);
        let bindings = bindings(device, &pipeline, &viewport, &instances, &clips);
        Self {
            pipeline,
            viewport,
            size: (0, 0),
            instances,
            clips,
            bindings,
        }
    }

    pub fn encode(
        &mut self,
        device: &Device,
        queue: &Queue,
        target: &TextureView,
        size: (u32, u32),
        clear: Color,
        batches: &Batches,
    ) -> CommandEncoder {
        if self.size != size {
            queue.write_buffer(
                &self.viewport,
                0,
                cast_slice(&[size.0 as f32, size.1 as f32]),
            );
            self.size = size;
        }
        let resized = upload(
            device,
            queue,
            &mut self.instances,
            cast_slice(&batches.instances),
        );
        let clips_resized = upload(device, queue, &mut self.clips, cast_slice(&batches.clips));
        if resized || clips_resized {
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
        let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
            label: Some("gui"),
            color_attachments: &[Some(RenderPassColorAttachment {
                view: target,
                resolve_target: None,
                depth_slice: None,
                ops: Operations {
                    load: LoadOp::Clear(anyrender_vello::wgpu::Color {
                        r: r * a,
                        g: g * a,
                        b: b * a,
                        a,
                    }),
                    store: StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bindings, &[]);
        for draw in &batches.draws {
            let [x, y, w, h] = draw.scissor;
            pass.set_scissor_rect(x, y, w, h);
            pass.draw(0..6, draw.range.clone());
        }
        drop(pass);
        encoder
    }
}
