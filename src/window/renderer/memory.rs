//! One cold start per process. Only built into the Linux benchmark test binary.
use std::fs::File;
use std::io::{BufWriter, Read, Write};
use std::sync::Arc;
use std::time::Instant;

use anyhow::{Context, Result, ensure};
use anyrender::WindowRenderer;
use blitz_dom::Document;
use blitz_shell::{BlitzShellProvider, BlitzShellProxy};
use blitz_traits::shell::{ColorScheme, Viewport};
use blitz_traits::time::Timestamp;
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::platform::wayland::EventLoopBuilderExtWayland;
use winit::window::{Theme, Window, WindowAttributes, WindowId};

use super::{Backend, Renderer, wgpu};
use crate::{Program, Request, cli::Scenario, scene};

#[derive(Default)]
struct Memory {
    rss: i64,
    pss: i64,
    private: i64,
}

impl Memory {
    fn parse(rollup: &str) -> Result<Self> {
        let kib = |key: &str| -> Result<i64> {
            let mut fields = rollup
                .lines()
                .find_map(|line| line.strip_prefix(key))
                .with_context(|| format!("missing {key} in smaps_rollup"))?
                .split_whitespace();
            let value = fields
                .next()
                .context("missing smaps value")?
                .parse::<i64>()?;
            ensure!(
                fields.next() == Some("kB"),
                "unexpected smaps unit for {key}"
            );
            Ok(value)
        };
        Ok(Self {
            rss: kib("Rss:")?,
            pss: kib("Pss:")?,
            private: kib("Private_Clean:")? + kib("Private_Dirty:")?,
        })
    }
}

struct Sample {
    stage: &'static str,
    elapsed_us: u128,
    memory: Memory,
    device_bytes: Option<(u64, u64)>,
}

struct Probe {
    rows: usize,
    buffer: String,
    since: Instant,
    samples: Vec<Sample>,
    result: Option<Result<()>>,
}

impl Probe {
    fn sample(&mut self, stage: &'static str) -> Result<()> {
        self.sample_gpu(stage, None)
    }

    fn sample_gpu(&mut self, stage: &'static str, device: Option<&wgpu::Device>) -> Result<()> {
        let elapsed_us = self.since.elapsed().as_micros();
        self.buffer.clear();
        File::open("/proc/self/smaps_rollup")?.read_to_string(&mut self.buffer)?;
        let memory = Memory::parse(&self.buffer)?;
        let device_bytes = device
            .and_then(wgpu::Device::generate_allocator_report)
            .map(|report| (report.total_allocated_bytes, report.total_reserved_bytes));
        self.samples.push(Sample {
            stage,
            elapsed_us,
            memory,
            device_bytes,
        });
        self.since = Instant::now();
        Ok(())
    }

    fn measure(&mut self, events: &dyn ActiveEventLoop) -> Result<()> {
        let (proxy, _queue) = BlitzShellProxy::new(events.create_proxy());
        let scenario = Scenario::App { count: self.rows };
        let attributes = WindowAttributes::default()
            .with_title(scenario.title())
            .with_decorations(false)
            .with_resizable(false)
            .with_surface_size(LogicalSize::new(scene::SIZE.0, scene::SIZE.1));
        let window: Arc<dyn Window> = Arc::from(events.create_window(attributes)?);
        let size = window.surface_size();
        let (width, height) = (size.width, size.height);
        ensure!(width != 0 && height != 0, "empty native surface");
        self.sample("window")?;

        let program = Program::dashboard("direct", &scene::data(scenario))?;
        let app = scene::app(&program);
        self.sample("bundle")?;
        let mut mount = app.initialize_with(|stage| self.sample(stage))?;
        self.sample("document")?;
        mount.turn(Request::Mount)?;
        self.sample("mount")?;

        let id = mount.document.id();
        let scale = window.scale_factor();
        let scheme = match window.theme() {
            Some(Theme::Dark) => ColorScheme::Dark,
            _ => ColorScheme::Light,
        };
        mount
            .document
            .set_viewport(Viewport::new(width, height, scale as f32, scheme));
        mount
            .document
            .set_shell_provider(Arc::new(BlitzShellProvider::new(
                window.clone(),
                proxy.clone(),
                id,
            )));
        mount.resolve_and_settle(Timestamp::ZERO, None);
        if let Some(error) = mount.take_error() {
            return Err(error);
        }
        self.sample("layout")?;

        let mut renderer = Renderer::new(events.owned_display_handle(), proxy, id);
        renderer.resume_with(Arc::new(window), width, height, |stage, device| {
            self.sample_gpu(stage, device).expect("sample GPU startup");
        });
        ensure!(renderer.complete_resume(), "window renderer did not resume");
        let device = match &renderer.backend {
            Backend::Gpu(gpu) => Some(&gpu.device),
            Backend::Cpu(_) => None,
            Backend::Suspended => anyhow::bail!("no active renderer"),
        };
        let started_on_gpu = device.is_some();
        self.sample_gpu(
            if started_on_gpu {
                "gpu_init"
            } else {
                "cpu_init"
            },
            device,
        )?;
        let mut drawn = false;
        renderer.render(|scene| {
            blitz_paint::paint_scene(scene, &mut mount.document, scale, width, height, 0, 0);
            drawn = true;
        });
        ensure!(drawn, "first frame skipped");
        if let Backend::Gpu(gpu) = &renderer.backend {
            gpu.device
                .poll(vello::wgpu::PollType::wait_indefinitely())?;
            gpu.check_device()?;
            self.sample_gpu("first_frame", Some(&gpu.device))?;
        } else {
            ensure!(!started_on_gpu, "GPU failed during first frame");
            self.sample("first_frame")?;
        }
        ensure!(
            mount.document.query_selector_all(".order").unwrap().len() == self.rows,
            "unexpected order count"
        );
        mount.dispose()?;
        let mut out = BufWriter::new(File::create("build/memory.csv")?);
        writeln!(
            out,
            "rows,width,height,stage,rss_kib,pss_kib,private_kib,delta_pss_kib,delta_private_kib,stage_us,wgpu_allocated_bytes,wgpu_reserved_bytes"
        )?;
        let mut prev = &self.samples[0].memory;
        for Sample {
            stage,
            elapsed_us,
            memory,
            device_bytes,
        } in &self.samples
        {
            write!(
                out,
                "{},{width},{height},{stage},{},{},{},{},{},{elapsed_us},",
                self.rows,
                memory.rss,
                memory.pss,
                memory.private,
                memory.pss - prev.pss,
                memory.private - prev.private
            )?;
            match device_bytes {
                Some((allocated, reserved)) => writeln!(out, "{allocated},{reserved}")?,
                None => writeln!(out, ",")?,
            }
            prev = memory;
        }
        out.flush()?;
        Ok(())
    }
}

impl ApplicationHandler for Probe {
    fn can_create_surfaces(&mut self, events: &dyn ActiveEventLoop) {
        self.result = Some(self.measure(events));
        events.exit();
    }

    fn window_event(&mut self, _: &dyn ActiveEventLoop, _: WindowId, _: WindowEvent) {}
}

#[test]
#[ignore = "run with ./profile.sh memory --rows 300 on a Linux desktop"]
fn startup() -> Result<()> {
    let mut probe = Probe {
        rows: std::env::var("BLITZ_MEMORY_ROWS")?.parse()?,
        buffer: String::with_capacity(2048),
        since: Instant::now(),
        samples: Vec::with_capacity(20),
        result: None,
    };
    probe.sample("process")?;
    let mut event_loop = EventLoop::builder().with_any_thread(true).build()?;
    event_loop
        .run_on_demand_ext()
        .context("no native event loop")?
        .run_app_on_demand(&mut probe)?;
    probe.result.context("no native window created")?
}

#[test]
fn distinguishes_proportional_and_private_pages() -> Result<()> {
    let rollup = "Rss: 100 kB\nPss_Dirty: 9 kB\nPss: 48 kB\nShared_Dirty: 8 kB\nPrivate_Clean: 11 kB\nPrivate_Dirty: 21 kB\n";
    let sample = Memory::parse(rollup)?;
    assert_eq!((sample.pss, sample.private), (48, 32));
    assert!(Memory::parse(rollup.split("Private_Dirty:").next().unwrap()).is_err());
    Ok(())
}
