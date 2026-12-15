//! Direct-to-swapchain GUI geometry. Only device discovery is shared with
//! wgpu_context: no SurfaceRenderer, storage texture or blit pass.
use std::mem::size_of_val;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use anyrender_vello::wgpu::{
    self, CompositeAlphaMode as Alpha, CurrentSurfaceTexture as Frame, TextureFormat as Format,
};
use peniko::Color;
use wgpu_context::{DeviceHandle, WGPUContext};

use super::{FrameProfile, Handle, PresentStatus, Stage};
use crate::app::paint::list::PaintList;
use batch::Batches;
use pipeline::Pipeline;

mod atlas;
mod batch;
mod layers;
mod pipeline;
#[cfg(test)]
mod tests;
mod textures;
mod vectors;

pub(super) struct Gui {
    surface: wgpu::Surface<'static>,
    window: Handle,
    handle: DeviceHandle,
    config: wgpu::SurfaceConfiguration,
    lost: Arc<AtomicBool>,
    pipeline: Pipeline,
    paint_list: PaintList,
    batches: Batches,
    base: Color,
    report: bool,
    first_frame: bool,
}

fn format(formats: &[Format]) -> Option<Format> {
    [
        Format::Bgra8Unorm,
        Format::Rgba8Unorm,
        Format::Bgra8UnormSrgb,
        Format::Rgba8UnormSrgb,
    ]
    .into_iter()
    .find(|f| formats.contains(f))
}

impl Gui {
    pub(super) fn new(
        window: Handle,
        width: u32,
        height: u32,
        transparent: bool,
    ) -> Option<Box<Self>> {
        let context = WGPUContext::new();
        let surface = context.create_surface(window.clone()).ok()?;
        let handle = pollster::block_on(context.create_device_handle(Some(&surface))).ok()?;
        if handle.adapter.get_info().device_type == wgpu::DeviceType::Cpu {
            return None;
        }
        let device = &handle.device;
        let lost = Arc::new(AtomicBool::new(false));
        let flag = lost.clone();
        device.set_device_lost_callback(move |_, _| flag.store(true, Ordering::Release));
        let flag = lost.clone();
        device.on_uncaptured_error(Arc::new(move |error| {
            flag.store(true, Ordering::Release);
            eprintln!("Glui: wgpu-gui: {error}");
        }));
        let caps = surface.get_capabilities(&handle.adapter);
        let format = format(&caps.formats)?;
        // Colors are already sRGB encoded. Blending through an sRGB view
        // would decode the destination and encode the source a second time.
        let view = format.remove_srgb_suffix();
        let mut view_formats = Vec::new();
        if view != format {
            view_formats.push(view);
        }
        let preferred = if !transparent {
            Alpha::Opaque
        } else if cfg!(target_vendor = "apple") {
            Alpha::PostMultiplied
        } else {
            Alpha::PreMultiplied
        };
        let alpha_mode = [preferred, Alpha::PreMultiplied, Alpha::PostMultiplied]
            .into_iter()
            .find(|m| caps.alpha_modes.contains(m))
            .or_else(|| caps.alpha_modes.first().copied())?;
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            color_space: wgpu::SurfaceColorSpace::Auto,
            width,
            height,
            present_mode: wgpu::PresentMode::Fifo,
            desired_maximum_frame_latency: 1,
            alpha_mode,
            view_formats,
        };
        surface.configure(device, &config);
        let pipeline = Pipeline::new(device, view);
        if lost.load(Ordering::Acquire) {
            return None;
        }
        let gui = Box::new(Self {
            surface,
            window,
            handle,
            config,
            lost,
            pipeline,
            paint_list: PaintList::default(),
            batches: Batches::default(),
            base: if transparent {
                Color::TRANSPARENT
            } else {
                Color::WHITE
            },
            report: std::env::var("GLUI_GPU_ALLOC_REPORT").as_deref() == Ok("1"),
            first_frame: true,
        });
        gui.report_allocator("init");
        Some(gui)
    }

    fn report_allocator(&self, checkpoint: &str) {
        if !self.report {
            return;
        }
        let report = self.handle.device.generate_allocator_report();
        eprintln!(
            "{}",
            serde_json::json!({
                "type":"gpu_allocator","backend":"wgpu-gui","checkpoint":checkpoint,
                "width":self.config.width,"height":self.config.height,
                "allocated_bytes":report.as_ref().map(|r|r.total_allocated_bytes),
                "reserved_bytes":report.as_ref().map(|r|r.total_reserved_bytes),
                "allocations":report.as_ref().map(|r|r.allocations.len()),
                "blocks":report.as_ref().map(|r|r.blocks.len()),
                "instances":self.batches.instances.len(),"batches":self.batches.draws.len(),
                "uploaded_bytes":self.pipeline.uploaded_bytes,
                "full_buffer_bytes":size_of_val(self.batches.instances.as_slice())
                    + size_of_val(self.batches.views.as_slice()) + size_of_val(self.batches.clips.as_slice()),
                "atlas_uploads":self.pipeline.resources.atlas.uploads,
            })
        );
    }

    pub(super) fn render(
        &mut self,
        size: (u32, u32),
        profile: &FrameProfile,
        draw: impl FnOnce(&mut PaintList),
        notify: impl FnOnce(),
    ) -> PresentStatus {
        if self.lost.load(Ordering::Acquire) {
            return PresentStatus::DeviceLost;
        }
        let acquire = profile.enter(Stage::Acquire);
        let device = &self.handle.device;
        let queue = &self.handle.queue;
        if (self.config.width, self.config.height) != size {
            (self.config.width, self.config.height) = size;
            self.surface.configure(device, &self.config);
            self.report_allocator("resize");
        }
        let (frame, suboptimal) = match self.surface.get_current_texture() {
            Frame::Success(f) => (f, false),
            Frame::Suboptimal(f) => (f, true),
            Frame::Timeout | Frame::Occluded => return self.finish(PresentStatus::SkippedRetry),
            Frame::Validation => return PresentStatus::DeviceLost,
            error @ (Frame::Lost | Frame::Outdated) => {
                if matches!(error, Frame::Lost) {
                    let Ok(surface) = self.handle.instance.create_surface(self.window.clone())
                    else {
                        return PresentStatus::DeviceLost;
                    };
                    self.surface = surface;
                }
                self.surface.configure(device, &self.config);
                return self.finish(PresentStatus::SkippedRetry);
            }
        };
        let target = frame.texture.create_view(&wgpu::TextureViewDescriptor {
            format: Some(self.config.format.remove_srgb_suffix()),
            ..Default::default()
        });
        drop(acquire);
        {
            let _encode = profile.enter(Stage::SceneEncode);
            draw(&mut self.paint_list);
            self.pipeline
                .prepare(device, queue, &mut self.batches, &mut self.paint_list, size);
        }
        {
            let _submit = profile.enter(Stage::RenderSubmit);
            let encoder = self.pipeline.encode(
                device,
                queue,
                &target,
                self.paint_list.clear.unwrap_or(self.base),
                &self.batches,
            );
            queue.submit([encoder.finish()]);
        }
        let _present = profile.enter(Stage::PresentReturn);
        notify();
        queue.present(frame);
        if suboptimal {
            self.surface.configure(device, &self.config);
        }
        let status = self.finish(PresentStatus::Presented);
        if self.report && status == PresentStatus::Presented {
            self.report_allocator(if self.first_frame {
                "first_frame"
            } else {
                "frame"
            });
            self.first_frame = false;
        }
        status
    }

    fn finish(&self, status: PresentStatus) -> PresentStatus {
        if self.handle.device.poll(wgpu::PollType::Poll).is_err()
            || self.lost.load(Ordering::Acquire)
        {
            PresentStatus::DeviceLost
        } else {
            status
        }
    }
}
