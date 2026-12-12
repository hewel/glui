use std::sync::Arc;

use anyhow::{Context, Result};
use anyrender::WindowRenderer;
use anyrender_vello_cpu::VelloCpuWindowRenderer;
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event::{
    ButtonSource, ElementState, MouseButton, PointerKind, PointerSource, WindowEvent,
};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, NamedKey};
use winit::window::{Window, WindowAttributes, WindowId};

use super::{App, Kind, SIZE};

pub(super) fn run(app: App) -> Result<()> {
    let mut event_loop = EventLoop::new().context("creating native event loop")?;
    event_loop.set_control_flow(ControlFlow::Wait);
    let mut handler = NativeWindow {
        app,
        renderer: VelloCpuWindowRenderer::new(),
        window: None,
        surface_size: None,
        pointer: None,
        shift: false,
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
    pointer: Option<PhysicalPosition<f64>>,
    shift: bool,
    error: Option<anyhow::Error>,
}

impl ApplicationHandler for NativeWindow {
    fn can_create_surfaces(&mut self, event_loop: &dyn ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attributes = WindowAttributes::default()
            .with_title("Gleam · Register VM")
            .with_min_surface_size(LogicalSize::new(360, 256))
            .with_surface_size(LogicalSize::new(SIZE.0, SIZE.1));
        match event_loop
            .create_window(attributes)
            .context("creating native window")
        {
            Ok(window) => {
                window.request_redraw();
                self.window = Some(Arc::new(window));
            }
            Err(error) => {
                self.error = Some(error);
                event_loop.exit();
            }
        }
    }

    fn window_event(&mut self, event_loop: &dyn ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let Some(window) = self.window.as_ref().filter(|window| window.id() == id) else {
            return;
        };
        if event_loop.exiting() {
            return;
        }

        let app = &mut self.app;
        let previous = (app.hovered, app.focused, app.pressed);
        let activate = match event {
            WindowEvent::CloseRequested | WindowEvent::Destroyed => {
                event_loop.exit();
                return;
            }
            WindowEvent::SurfaceResized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                window.request_redraw();
                return;
            }
            WindowEvent::RedrawRequested => {
                let size = window.surface_size();
                if size.width == 0 || size.height == 0 {
                    return;
                }
                match self.surface_size {
                    None => {
                        self.renderer
                            .resume(window.clone(), size.width, size.height, || {});
                        self.renderer.complete_resume();
                    }
                    Some(old) if old != size => self.renderer.set_size(size.width, size.height),
                    Some(_) => {}
                }
                self.surface_size = Some(size);

                let scale = window.scale_factor();
                let pressed = app.pressed.filter(|&i| app.hovered == Some(i));
                self.renderer.render(|target| {
                    app.painter.paint(
                        &app.scene,
                        target,
                        (size.width, size.height),
                        scale,
                        app.hovered,
                        app.focused,
                        pressed,
                    );
                    window.pre_present_notify();
                });
                // Layout may have moved a button under a stationary pointer.
                let hovered = self.pointer.and_then(|position| button_at(app, position));
                if app.hovered != hovered {
                    app.hovered = hovered;
                    window.request_redraw();
                }
                return;
            }
            WindowEvent::PointerEntered {
                kind: PointerKind::Mouse,
                position,
                ..
            }
            | WindowEvent::PointerMoved {
                source: PointerSource::Mouse,
                position,
                ..
            } => {
                self.pointer = Some(position);
                app.hovered = button_at(app, position);
                None
            }
            WindowEvent::PointerLeft {
                kind: PointerKind::Mouse,
                ..
            } => {
                self.pointer = None;
                app.hovered = None;
                None
            }
            WindowEvent::PointerButton {
                button: ButtonSource::Mouse(MouseButton::Left),
                position,
                state,
                ..
            } => {
                self.pointer = Some(position);
                app.hovered = button_at(app, position);
                match state {
                    ElementState::Pressed => {
                        app.focused = app.hovered;
                        app.pressed = app.hovered;
                        None
                    }
                    ElementState::Released => {
                        app.pressed.take().filter(|&i| app.hovered == Some(i))
                    }
                }
            }
            WindowEvent::Focused(false) => {
                self.shift = false;
                app.pressed = None;
                None
            }
            WindowEvent::ModifiersChanged(modifiers) => {
                self.shift = modifiers.state().shift_key();
                return;
            }
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } if event.state == ElementState::Pressed && !event.repeat => {
                match event.logical_key.as_ref() {
                    Key::Named(NamedKey::Tab) => {
                        tab(app, self.shift);
                        None
                    }
                    Key::Named(NamedKey::Enter) | Key::Character(" ") => app.focused,
                    _ => return,
                }
            }
            _ => return,
        };

        if let Some(index) = activate
            && let Err(error) = app.activate(index)
        {
            self.error = Some(error);
            event_loop.exit();
            return;
        }
        if activate.is_some() || previous != (app.hovered, app.focused, app.pressed) {
            window.request_redraw();
        }
    }
}

fn button_at(app: &App, position: PhysicalPosition<f64>) -> Option<usize> {
    app.painter
        .hit(position.x, position.y)
        .filter(|&i| app.scene.nodes[i].kind == Kind::Button)
}

fn tab(app: &mut App, reverse: bool) {
    let nodes = &app.scene.nodes;
    let is_button = |&i: &usize| nodes[i].kind == Kind::Button;
    app.focused = if reverse {
        let at = app.focused.unwrap_or(nodes.len());
        (0..at).rev().chain((at..nodes.len()).rev()).find(is_button)
    } else {
        let at = app.focused.map_or(0, |i| i + 1);
        (at..nodes.len()).chain(0..at).find(is_button)
    };
}
