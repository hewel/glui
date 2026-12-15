use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use anyrender_vello::{
    VelloScenePainter,
    wgpu::{self, CompositeAlphaMode as Alpha, TextureFormat, TextureUsages},
};
use peniko::Color;
use wgpu_context::{
    AlphaConversion, SurfaceRenderer, SurfaceRendererConfiguration, TextureConfiguration,
    WGPUContext,
};

use super::{FrameProfile, Handle, PresentStatus, Stage};

mod pipeline;

pub(super) struct Gpu {
    surface: SurfaceRenderer<'static>,
    renderer: vello::Renderer,
    scene: vello::Scene,
    base_color: Color,
    lost: Arc<AtomicBool>,
}

fn report_allocator(surface: &SurfaceRenderer<'_>, checkpoint: &str) {
    if std::env::var("GLUI_GPU_ALLOC_REPORT").as_deref() != Ok("1") {
        return;
    }
    let report = surface.device().generate_allocator_report();
    eprintln!(
        "{}",
        serde_json::json!({
            "type": "gpu_allocator", "checkpoint": checkpoint,
            "width": surface.config.width, "height": surface.config.height,
            "allocated_bytes": report.as_ref().map(|r| r.total_allocated_bytes),
            "reserved_bytes": report.as_ref().map(|r| r.total_reserved_bytes),
            "allocations": report.as_ref().map(|r| r.allocations.len()),
            "blocks": report.as_ref().map(|r| r.blocks.len()),
        })
    );
}

impl Gpu {
    pub(super) fn new(
        window: Handle,
        width: u32,
        height: u32,
        transparent: bool,
    ) -> Option<Box<Self>> {
        // The cache has to be created on this exact device, before Vello builds
        // its shaders. VelloWindowRenderer only exposes the device afterwards.
        let context = WGPUContext::with_features_and_limits(
            Some(wgpu::Features::CLEAR_TEXTURE | wgpu::Features::PIPELINE_CACHE),
            None,
        );
        let surface = context.create_surface(window).ok()?;
        let handle = pollster::block_on(context.create_device_handle(Some(&surface))).ok()?;
        let info = handle.adapter.get_info();
        if info.device_type == wgpu::DeviceType::Cpu {
            return None;
        }
        let lost = Arc::new(AtomicBool::new(false));
        let flag = lost.clone();
        handle
            .device
            .set_device_lost_callback(move |_, _| flag.store(true, Ordering::Release));

        let modes = surface.get_capabilities(&handle.adapter).alpha_modes;
        let preferred = if !transparent {
            Alpha::Opaque
        } else if cfg!(target_vendor = "apple") {
            Alpha::PostMultiplied
        } else {
            Alpha::PreMultiplied
        };
        let alpha_mode = [preferred, Alpha::PreMultiplied, Alpha::PostMultiplied]
            .into_iter()
            .find(|mode| modes.contains(mode))
            .or_else(|| modes.first().copied())?;
        // As in anyrender_vello, Apple reports post-multiplied for a surface
        // that expects premultiplied pixels (wgpu#9896).
        let premultiply = alpha_mode == Alpha::PreMultiplied
            || cfg!(target_vendor = "apple") && alpha_mode == Alpha::PostMultiplied;
        let surface = SurfaceRenderer::new(
            surface,
            SurfaceRendererConfiguration {
                usage: TextureUsages::RENDER_ATTACHMENT,
                formats: vec![TextureFormat::Rgba8Unorm, TextureFormat::Bgra8Unorm],
                width,
                height,
                present_mode: wgpu::PresentMode::AutoVsync,
                desired_maximum_frame_latency: 1,
                alpha_mode,
                view_formats: vec![],
            },
            Some(TextureConfiguration {
                usage: TextureUsages::STORAGE_BINDING | TextureUsages::TEXTURE_BINDING,
                format: TextureFormat::Rgba8Unorm,
                alpha_conversion: premultiply.then_some(AlphaConversion::Premultiply),
            }),
            handle,
        )
        .ok()?;
        let renderer = pipeline::renderer(surface.device(), &info)?;
        report_allocator(&surface, "init");
        Some(Box::new(Self {
            surface,
            renderer,
            scene: vello::Scene::new(),
            lost,
            base_color: if transparent {
                Color::TRANSPARENT
            } else {
                Color::WHITE
            },
        }))
    }

    pub(super) fn render(
        &mut self,
        width: u32,
        height: u32,
        profile: &FrameProfile,
        draw: impl FnOnce(&mut VelloScenePainter<'_, '_>),
        notify: impl FnOnce(),
    ) -> PresentStatus {
        if self.lost.load(Ordering::Acquire) {
            return PresentStatus::DeviceLost;
        }
        let acquire = profile.enter(Stage::Acquire);
        let surface = &mut self.surface;
        if (surface.config.width, surface.config.height) != (width, height) {
            surface.resize(width, height);
            report_allocator(surface, "resize");
        }
        // With an intermediate texture the blit normally acquires the surface.
        // Acquire first: a Wayland frame callback must not wait on a skipped commit.
        if surface.ensure_current_surface_texture().is_err() {
            return self.finish(PresentStatus::SkippedRetry);
        }
        let Ok(target) = surface.target_texture_view() else {
            surface.clear_surface_texture();
            return self.finish(PresentStatus::SkippedRetry);
        };
        drop(acquire);
        {
            let _encode = profile.enter(Stage::SceneEncode);
            self.scene.reset();
            draw(&mut VelloScenePainter::new(&mut self.scene));
        }
        let submit = profile.enter(Stage::RenderSubmit);
        if self
            .renderer
            .render_to_texture(
                surface.device(),
                surface.queue(),
                &self.scene,
                &target,
                &vello::RenderParams {
                    base_color: self.base_color,
                    width,
                    height,
                    antialiasing_method: vello::AaConfig::Msaa16,
                },
            )
            .is_err()
        {
            return PresentStatus::DeviceLost;
        }
        drop(submit);
        let _present = profile.enter(Stage::PresentReturn);
        notify();
        if surface.maybe_blit_and_present().is_err() {
            return self.finish(PresentStatus::SkippedRetry);
        }
        self.finish(PresentStatus::Presented)
    }

    fn finish(&self, status: PresentStatus) -> PresentStatus {
        // The surface's frame latency limit provides backpressure, not a CPU fence.
        if self.surface.device().poll(wgpu::PollType::Poll).is_err()
            || self.lost.load(Ordering::Acquire)
        {
            PresentStatus::DeviceLost
        } else {
            status
        }
    }
}
