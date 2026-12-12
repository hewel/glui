use std::sync::{Arc, OnceLock};

use anyhow::{Context, Result, bail, ensure};
use anyrender::{RenderContext, WindowHandle, WindowRenderer};
use anyrender_vello::VelloScenePainter;
use anyrender_vello_cpu::VelloCpuWindowRenderer;
use blitz_shell::{BlitzShellEvent, BlitzShellProxy};
use vello::{AaConfig, RenderParams, peniko::Color, wgpu};
use wgpu::{Backends, CurrentSurfaceTexture, TextureFormat, TextureUsages};
use winit::event_loop::OwnedDisplayHandle;

mod compute;
#[cfg(all(test, feature = "gui-bench", target_os = "linux"))]
mod memory;
mod painter;
use painter::Painter;

pub(super) struct Renderer {
    display: OwnedDisplayHandle,
    backend: Backend,
    size: (u32, u32),
    proxy: BlitzShellProxy,
    doc_id: usize,
}

enum Backend {
    Suspended,
    Gpu(Box<Gpu>),
    Cpu(Box<VelloCpuWindowRenderer>),
}

impl Renderer {
    pub(super) fn new(display: OwnedDisplayHandle, proxy: BlitzShellProxy, doc_id: usize) -> Self {
        Self {
            display,
            backend: Backend::Suspended,
            size: (0, 0),
            proxy,
            doc_id,
        }
    }

    fn resume_with(
        &mut self,
        window: Arc<dyn WindowHandle>,
        width: u32,
        height: u32,
        sample: impl FnMut(&'static str, Option<&wgpu::Device>),
    ) {
        self.size = (width.max(1), height.max(1));
        match Gpu::new(self.display.clone(), window.clone(), self.size, sample) {
            Ok(gpu) => self.backend = Backend::Gpu(Box::new(gpu)),
            Err(error) => self.fallback(window, error),
        }
    }

    fn fallback(&mut self, window: Arc<dyn WindowHandle>, error: anyhow::Error) {
        eprintln!("Vello CPU fallback: {error:#}");
        // Release the swapchain before softbuffer attaches to the same native window.
        self.backend = Backend::Suspended;
        let mut cpu = Box::new(VelloCpuWindowRenderer::new());
        cpu.resume(window, self.size.0, self.size.1, || {});
        cpu.complete_resume();
        self.backend = Backend::Cpu(cpu);
    }
}

impl RenderContext for Renderer {}

impl WindowRenderer for Renderer {
    type ScenePainter<'a> = Painter<'a>;

    fn resume<F: FnOnce() + 'static>(
        &mut self,
        window: Arc<dyn WindowHandle>,
        width: u32,
        height: u32,
        on_ready: F,
    ) {
        self.resume_with(window, width, height, |_, _| {});
        on_ready();
    }

    fn complete_resume(&mut self) -> bool {
        self.is_active()
    }

    fn is_active(&self) -> bool {
        !matches!(self.backend, Backend::Suspended)
    }

    fn suspend(&mut self) {
        self.backend = Backend::Suspended;
    }

    fn set_size(&mut self, width: u32, height: u32) {
        if self.size == (width, height) {
            return;
        }
        self.size = (width, height);
        if let Backend::Cpu(cpu) = &mut self.backend
            && width != 0
            && height != 0
        {
            cpu.set_size(width, height);
        }
    }

    fn render<F: FnOnce(&mut Painter<'_>)>(&mut self, draw: F) {
        if self.size.0 == 0 || self.size.1 == 0 {
            return;
        }
        match &mut self.backend {
            Backend::Suspended => {}
            Backend::Cpu(cpu) => cpu.render(|scene| draw(&mut Painter::Cpu(scene))),
            Backend::Gpu(gpu) => {
                if let Err(error) = gpu.present(draw, self.size) {
                    let window = gpu.window.clone();
                    self.fallback(window, error);
                    // Drawing consumes a FnOnce. Repaint on the new surface rather
                    // than copying every frame into a second command buffer.
                    self.proxy.send_event(BlitzShellEvent::RequestRedraw {
                        doc_id: self.doc_id,
                    });
                }
            }
        }
    }
}

// anyrender_vello 0.17's window renderer unwraps surface, device and pipeline
// creation. Use its scene painter with the fallible wgpu/Vello APIs instead.
struct Gpu {
    surface: wgpu::Surface<'static>,
    window: Arc<dyn WindowHandle>,
    config: wgpu::SurfaceConfiguration,
    device: wgpu::Device,
    queue: wgpu::Queue,
    failure: Arc<OnceLock<String>>,
    renderer: compute::SceneRenderer,
    scene: vello::Scene,
    target: wgpu::TextureView,
    blitter: wgpu::util::TextureBlitter,
}

impl Gpu {
    fn new(
        display: OwnedDisplayHandle,
        window: Arc<dyn WindowHandle>,
        size: (u32, u32),
        mut sample: impl FnMut(&'static str, Option<&wgpu::Device>),
    ) -> Result<Self> {
        let mut desc =
            wgpu::InstanceDescriptor::new_with_display_handle_from_env(Box::new(display.clone()));
        desc.backends &= wgpu::Instance::enabled_backend_features();
        ensure!(!desc.backends.is_empty(), "no enabled wgpu backend");

        // wgpu loads every requested driver when creating the instance. Don't load
        // GL alongside a working primary backend, or enable a backend the user excluded.
        let secondary = desc.backends & Backends::SECONDARY;
        if secondary.is_empty() || !desc.backends.intersects(Backends::PRIMARY) {
            return Self::open(desc, window, size, &mut sample);
        }
        desc.backends -= secondary;
        Self::open(desc, window.clone(), size, &mut sample).or_else(|primary| {
            let mut fallback =
                wgpu::InstanceDescriptor::new_with_display_handle_from_env(Box::new(display));
            fallback.backends = secondary;
            Self::open(fallback, window, size, &mut sample)
                .with_context(|| format!("primary GPU failed: {primary:#}; secondary GPU failed"))
        })
    }

    fn open(
        desc: wgpu::InstanceDescriptor,
        window: Arc<dyn WindowHandle>,
        (width, height): (u32, u32),
        sample: &mut impl FnMut(&'static str, Option<&wgpu::Device>),
    ) -> Result<Self> {
        let instance = wgpu::Instance::new(desc);
        sample("gpu_instance", None);
        let surface = instance.create_surface(window.clone())?;
        sample("gpu_surface", None);
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            compatible_surface: Some(&surface),
            power_preference: wgpu::PowerPreference::from_env().unwrap_or_default(),
            ..Default::default()
        }))?;
        let info = adapter.get_info();
        ensure!(
            info.device_type != wgpu::DeviceType::Cpu,
            "software adapter: {}",
            info.name
        );
        ensure!(
            adapter
                .get_downlevel_capabilities()
                .flags
                .contains(wgpu::DownlevelFlags::COMPUTE_SHADERS),
            "no compute shaders on {}",
            info.name
        );
        let format = surface
            .get_capabilities(&adapter)
            .formats
            .into_iter()
            .find(|f| matches!(f, TextureFormat::Bgra8Unorm | TextureFormat::Rgba8Unorm))
            .context("no compatible Vello surface format")?;
        sample("gpu_adapter", None);
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
                required_features: adapter.features() & wgpu::Features::CLEAR_TEXTURE,
                memory_hints: wgpu::MemoryHints::MemoryUsage,
                ..Default::default()
            }))?;
        let failure = Arc::new(OnceLock::new());
        let lost = failure.clone();
        device.set_device_lost_callback(move |reason, message| {
            let _ = lost.set(format!("GPU device lost ({reason:?}): {message}"));
        });
        let errors = failure.clone();
        device.on_uncaptured_error(Arc::new(move |error: wgpu::Error| {
            let _ = errors.set(error.to_string());
        }));
        sample("gpu_device", Some(&device));
        let config = wgpu::SurfaceConfiguration {
            usage: TextureUsages::RENDER_ATTACHMENT,
            format,
            width,
            height,
            present_mode: wgpu::PresentMode::AutoVsync,
            desired_maximum_frame_latency: 1,
            alpha_mode: wgpu::CompositeAlphaMode::Auto,
            view_formats: vec![],
            color_space: wgpu::SurfaceColorSpace::Auto,
        };
        surface.configure(&device, &config);
        sample("gpu_swapchain", Some(&device));
        let target = Self::target(&device, &config);
        sample("gpu_target", Some(&device));
        let blitter = wgpu::util::TextureBlitter::new(&device, format);
        sample("gpu_blitter", Some(&device));
        let renderer = compute::SceneRenderer::new(&device)?;
        sample("gpu_vello", Some(&device));
        let gpu = Self {
            surface,
            window,
            config,
            device,
            queue,
            failure,
            renderer,
            scene: vello::Scene::new(),
            target,
            blitter,
        };
        gpu.check_device()?;
        eprintln!("Vello GPU: {} ({:?})", info.name, info.backend);
        Ok(gpu)
    }

    fn check_device(&self) -> Result<()> {
        if let Some(message) = self.failure.get() {
            bail!("{message}");
        }
        Ok(())
    }

    // Vello writes an RGBA storage texture, not the window's BGRA swapchain.
    fn target(device: &wgpu::Device, config: &wgpu::SurfaceConfiguration) -> wgpu::TextureView {
        device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("Vello color"),
                size: wgpu::Extent3d {
                    width: config.width,
                    height: config.height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: TextureFormat::Rgba8Unorm,
                usage: TextureUsages::STORAGE_BINDING | TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&Default::default())
    }

    fn present(
        &mut self,
        draw: impl FnOnce(&mut Painter<'_>),
        (width, height): (u32, u32),
    ) -> Result<()> {
        self.check_device()?;
        if (width, height) != (self.config.width, self.config.height) {
            self.config.width = width;
            self.config.height = height;
            self.surface.configure(&self.device, &self.config);
            self.target = Self::target(&self.device, &self.config);
            self.check_device()?;
        }
        let mut texture = self.surface.get_current_texture();
        if matches!(texture, CurrentSurfaceTexture::Outdated) {
            self.surface.configure(&self.device, &self.config);
            self.check_device()?;
            texture = self.surface.get_current_texture();
        }
        let output = match texture {
            CurrentSurfaceTexture::Success(output) | CurrentSurfaceTexture::Suboptimal(output) => {
                output
            }
            CurrentSurfaceTexture::Timeout | CurrentSurfaceTexture::Occluded => {
                return self.check_device();
            }
            other => bail!("cannot acquire window texture: {other:?}"),
        };
        self.scene.reset();
        draw(&mut Painter::Gpu(VelloScenePainter::new(&mut self.scene)));
        let view = output.texture.create_view(&Default::default());
        self.renderer.render(
            &self.device,
            &self.queue,
            &self.scene,
            &self.target,
            &RenderParams {
                base_color: Color::WHITE,
                width,
                height,
                antialiasing_method: AaConfig::Msaa16,
            },
            |encoder| {
                self.blitter
                    .copy(&self.device, encoder, &self.target, &view)
            },
        )?;
        self.check_device()?;
        self.queue.present(output);
        self.check_device()
    }
}
