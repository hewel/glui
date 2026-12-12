use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use anyhow::{Context, Result};
use anyrender::WindowRenderer;
use anyrender_vello_cpu::VelloCpuWindowRenderer;
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalSize};
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{Window, WindowAttributes, WindowId};

use super::App;

mod editor;
mod focus;
mod input;
mod pointer;

pub(super) fn run(app: App) -> Result<()> {
    let mut event_loop = EventLoop::new().context("creating native event loop")?;
    event_loop.set_control_flow(ControlFlow::Wait);
    let mut handler = NativeWindow {
        app,
        renderer: VelloCpuWindowRenderer::new(),
        window: None,
        surface_size: None,
        input: input::Input::default(),
        closing: None,
        error: None,
    };
    let result = event_loop
        .run_on_demand_ext()
        .context("native event loop cannot return to caller")?
        .run_app_on_demand(&mut handler);
    match handler.error {
        Some(error) => Err(error),
        None => result.context("running native event loop"),
    }
}

struct NativeWindow {
    app: App,
    renderer: VelloCpuWindowRenderer,
    window: Option<Arc<Box<dyn Window>>>,
    surface_size: Option<PhysicalSize<u32>>,
    input: input::Input,
    closing: Option<Instant>,
    error: Option<anyhow::Error>,
}

impl ApplicationHandler for NativeWindow {
    fn can_create_surfaces(&mut self, event_loop: &dyn ActiveEventLoop) {
        if let Some(window) = &self.window {
            window.request_redraw();
            return;
        }
        let (width, height) = self.app.size;
        let min_width = if width >= 540 { 540 } else { width.min(360) };
        let attributes = WindowAttributes::default()
            .with_title(&self.app.title)
            .with_min_surface_size(LogicalSize::new(min_width, height.min(256)))
            .with_surface_size(LogicalSize::new(width, height));
        let result = event_loop
            .create_window(attributes)
            .context("creating native window")
            .and_then(|window| {
                self.input.open(&mut self.app, window.as_ref())?;
                window.request_redraw();
                self.window = Some(Arc::new(window));
                Ok(())
            });
        self.finish(event_loop, result);
    }

    fn suspended(&mut self, event_loop: &dyn ActiveEventLoop) {
        if let Some(window) = &self.window {
            let window = window.as_ref().as_ref();
            let result = self
                .input
                .window_focus(&mut self.app, window, false)
                .and_then(|_| {
                    self.app.event("background", "true")?;
                    self.input.settle(&mut self.app, window)?;
                    Ok(())
                });
            self.finish(event_loop, result);
        }
    }

    fn resumed(&mut self, event_loop: &dyn ActiveEventLoop) {
        if let Some(window) = &self.window {
            let window = window.as_ref().as_ref();
            let result = self.app.event("background", "false").and_then(|()| {
                self.input
                    .window_focus(&mut self.app, window, window.has_focus())?;
                self.input.settle(&mut self.app, window)?;
                window.request_redraw();
                Ok(())
            });
            self.finish(event_loop, result);
        }
    }

    fn destroy_surfaces(&mut self, _: &dyn ActiveEventLoop) {
        if self.surface_size.take().is_some() {
            self.renderer.suspend();
        }
    }

    fn window_event(&mut self, event_loop: &dyn ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let Some(handle) = self.window.as_ref().filter(|window| window.id() == id) else {
            return;
        };
        if event_loop.exiting() || self.closing.is_some() {
            return;
        }
        let window = handle.as_ref().as_ref();
        let result = match event {
            WindowEvent::CloseRequested | WindowEvent::Destroyed => {
                self.closing = Some(Instant::now() + Duration::from_secs(5));
                self.app.event("close", "")
            }
            WindowEvent::RedrawRequested => {
                let size = window.surface_size();
                if size.width == 0 || size.height == 0 {
                    return;
                }
                match self.surface_size {
                    None => {
                        self.renderer
                            .resume(handle.clone(), size.width, size.height, || {});
                        self.renderer.complete_resume();
                    }
                    Some(old) if old != size => self.renderer.set_size(size.width, size.height),
                    Some(_) => {}
                }
                self.surface_size = Some(size);
                let app = &mut self.app;
                self.input.prepare_frame(app, window).map(|()| {
                    let scale = window.scale_factor();
                    let focused = app.focused.filter(|_| self.input.active);
                    let pressed = app.pressed.filter(|&id| app.hovered == Some(id));
                    self.renderer.render(|target| {
                        app.painter.paint(
                            &app.scene,
                            target,
                            (size.width, size.height),
                            scale,
                            app.hovered,
                            focused,
                            pressed,
                        );
                        window.pre_present_notify();
                    });
                })
            }
            event => self
                .input
                .event(&mut self.app, window, event)
                .map(|changed| {
                    if changed {
                        window.request_redraw();
                    }
                }),
        };
        self.finish(event_loop, result);
    }

    fn about_to_wait(&mut self, event_loop: &dyn ActiveEventLoop) {
        if let Some(limit) = self.closing {
            // Dispatch storage completions so a close subscription can sequence
            // writes. Do not keep the window alive for subscriptions or HTTP.
            if let Err(error) = self.app.poll_effects() {
                self.finish(event_loop, Err(error));
            } else if !self.app.effects.pending_io() || Instant::now() >= limit {
                if self.app.scene.prevent_close() {
                    self.closing = None;
                    if let Some(handle) = &self.window {
                        handle.request_redraw();
                    }
                } else {
                    event_loop.exit();
                }
            } else {
                let next = self.app.effects.deadline().unwrap_or(limit).min(limit);
                event_loop.set_control_flow(ControlFlow::WaitUntil(next));
            }
            return;
        }
        match self.app.tick() {
            Ok(true) => {
                if let Some(handle) = &self.window {
                    let window = handle.as_ref().as_ref();
                    let result = if std::mem::take(&mut self.app.reopened) {
                        self.input.open(&mut self.app, window)
                    } else {
                        self.input.settle(&mut self.app, window).map(|_| ())
                    };
                    if let Err(error) = result {
                        self.finish(event_loop, Err(error));
                        return;
                    }
                    window.set_title(&self.app.title);
                    window.request_redraw();
                }
            }
            Ok(false) => {}
            Err(error) => {
                self.finish(event_loop, Err(error));
                return;
            }
        }
        event_loop.set_control_flow(
            self.app
                .deadline()
                .map_or(ControlFlow::Wait, ControlFlow::WaitUntil),
        );
    }
}

impl NativeWindow {
    fn finish(&mut self, event_loop: &dyn ActiveEventLoop, result: Result<()>) {
        if let Err(error) = result {
            self.error = Some(error);
            event_loop.exit();
        }
    }
}
