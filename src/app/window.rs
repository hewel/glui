use std::sync::Arc;

use anyhow::{Context, Result};
use anyrender::WindowRenderer;
use anyrender_vello_cpu::VelloCpuWindowRenderer;
use kurbo::Rect;
use unicode_segmentation::UnicodeSegmentation;
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event::{
    ButtonSource, ElementState, Ime, KeyEvent, MouseButton, MouseScrollDelta, PointerKind,
    PointerSource, WindowEvent,
};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, ModifiersState, NamedKey};
use winit::window::{
    ImeCapabilities, ImeEnableRequest, ImeRequest, ImeRequestData, Window, WindowAttributes,
    WindowId,
};

use super::{App, Kind, Node, NodeId, paint::focusable};

pub(super) fn run(app: App) -> Result<()> {
    let mut event_loop = EventLoop::new().context("creating native event loop")?;
    event_loop.set_control_flow(ControlFlow::Wait);
    let mut handler = NativeWindow {
        app,
        renderer: VelloCpuWindowRenderer::new(),
        window: None,
        surface_size: None,
        pointer: None,
        modifiers: ModifiersState::empty(),
        active: false,
        reveal_focus: false,
        ime: ImeState::default(),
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
    modifiers: ModifiersState,
    active: bool,
    reveal_focus: bool,
    ime: ImeState,
    error: Option<anyhow::Error>,
}

enum Action {
    Activate(NodeId),
    Input(NodeId, String),
}

#[derive(Default)]
struct ImeState {
    field: Option<NodeId>,
    area: Option<Rect>,
}

impl ImeState {
    fn sync(&mut self, window: &dyn Window, app: &mut App, active: bool) {
        let field = app
            .focused
            .filter(|&id| active && app.scene.node(id).is_some_and(|node| node.input.is_some()));
        let area = field.and_then(|id| app.painter.visible_rect(id));
        if self.field != field {
            app.painter.clear_preedit();
            if self.field.is_some() {
                let _ = window.request_ime_update(ImeRequest::Disable);
            }
            if field.is_some() {
                let request = ImeEnableRequest::new(
                    ImeCapabilities::new().with_cursor_area(),
                    ime_area(area.unwrap_or(Rect::ZERO)),
                )
                .unwrap();
                // Some backends don't support system IME. KeyboardInput still handles
                // ordinary printable text and any dead-key composition from the backend.
                let _ = window.request_ime_update(ImeRequest::Enable(request));
            }
        } else if self.area != area
            && let Some(area) = area
        {
            let _ = window.request_ime_update(ImeRequest::Update(ime_area(area)));
        }
        self.field = field;
        self.area = area;
    }
}

fn ime_area(rect: Rect) -> ImeRequestData {
    ImeRequestData::default().with_cursor_area(
        PhysicalPosition::new(rect.x0.round() as i32, rect.y0.round() as i32).into(),
        PhysicalSize::new(rect.width().ceil() as u32, rect.height().ceil() as u32).into(),
    )
}

impl ApplicationHandler for NativeWindow {
    fn can_create_surfaces(&mut self, event_loop: &dyn ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let (width, height) = self.app.size;
        let min_width = if width >= 540 { 540 } else { width.min(360) };
        let attributes = WindowAttributes::default()
            .with_title(&self.app.title)
            .with_min_surface_size(LogicalSize::new(min_width, height.min(256)))
            .with_surface_size(LogicalSize::new(width, height));
        match event_loop
            .create_window(attributes)
            .context("creating native window")
        {
            Ok(window) => {
                self.active = window.has_focus();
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
        let Some(handle) = self.window.as_ref().filter(|window| window.id() == id) else {
            return;
        };
        if event_loop.exiting() {
            return;
        }

        let window = handle.as_ref().as_ref();
        let app = &mut self.app;
        let previous = (app.hovered, app.focused, app.pressed);
        let mut redraw = false;
        let action = match event {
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
                            .resume(handle.clone(), size.width, size.height, || {});
                        self.renderer.complete_resume();
                    }
                    Some(old) if old != size => self.renderer.set_size(size.width, size.height),
                    Some(_) => {}
                }
                self.surface_size = Some(size);

                let scale = window.scale_factor();
                let size = (size.width, size.height);
                app.painter.prepare(&app.scene, size, scale);
                if std::mem::take(&mut self.reveal_focus)
                    && let Some(id) = app.focused
                {
                    app.painter.reveal(id);
                }

                // A list update or scroll can move a control under a stationary pointer.
                app.hovered = self.pointer.and_then(|position| control_at(app, position));
                self.ime.sync(window, app, self.active);
                let focused = app.focused.filter(|_| self.active);
                let pressed = app.pressed.filter(|&id| app.hovered == Some(id));
                self.renderer.render(|target| {
                    app.painter.paint(
                        &app.scene,
                        target,
                        size,
                        scale,
                        app.hovered,
                        focused,
                        pressed,
                    );
                    window.pre_present_notify();
                });
                return;
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let dy = match delta {
                    MouseScrollDelta::LineDelta(_, y) => {
                        f64::from(y) * 40.0 * window.scale_factor()
                    }
                    MouseScrollDelta::PixelDelta(position) => position.y,
                    _ => return,
                };
                if !app.painter.scroll_by(-dy) {
                    return;
                }
                self.reveal_focus = false;
                app.hovered = self.pointer.and_then(|position| control_at(app, position));
                redraw = true;
                None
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
                app.hovered = control_at(app, position);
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
                let size = window.surface_size();
                app.painter
                    .prepare(&app.scene, (size.width, size.height), window.scale_factor());
                app.hovered = control_at(app, position);
                match state {
                    ElementState::Pressed => {
                        self.reveal_focus = false;
                        app.focused = app.hovered;
                        app.pressed = app.hovered.filter(|&id| {
                            app.scene.node(id).is_some_and(|node| {
                                node.kind != Kind::Input && node.click.is_some()
                            })
                        });
                        None
                    }
                    ElementState::Released => app
                        .pressed
                        .take()
                        .filter(|&id| app.hovered == Some(id))
                        .map(Action::Activate),
                }
            }
            WindowEvent::Focused(active) => {
                self.active = active;
                if !active {
                    self.modifiers = ModifiersState::empty();
                    app.pressed = None;
                }
                redraw = true;
                None
            }
            WindowEvent::ModifiersChanged(modifiers) => {
                self.modifiers = modifiers.state();
                return;
            }
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } if event.state == ElementState::Pressed => {
                if app.painter.is_composing() {
                    // The backend normally handles these keys while composing. Don't
                    // submit or edit the controlled value if it also forwards one.
                    return;
                }
                if event.logical_key == Key::Named(NamedKey::Tab) {
                    tab(app, self.modifiers.shift_key());
                    self.reveal_focus = true;
                    redraw = true;
                    None
                } else {
                    app.focused
                        .and_then(|id| app.scene.node(id))
                        .and_then(|node| keyboard_action(node, &event, self.modifiers))
                }
            }
            WindowEvent::Ime(Ime::Preedit(text, cursor)) => {
                let Some(id) = self.ime.field else {
                    return;
                };
                app.painter
                    .set_preedit(id, text, cursor.map(|(_, end)| end));
                redraw = true;
                None
            }
            WindowEvent::Ime(Ime::Commit(text)) => {
                redraw = app.painter.clear_preedit();
                self.ime
                    .field
                    .and_then(|id| app.scene.node(id))
                    .and_then(|node| append_text(node, &text))
            }
            WindowEvent::Ime(Ime::Disabled) => {
                redraw = app.painter.clear_preedit();
                None
            }
            _ => return,
        };

        if let Some(action) = action {
            let rank = app.focused.and_then(|id| {
                app.scene
                    .nodes
                    .iter()
                    .filter(|node| focusable(node))
                    .position(|node| node.id == id)
            });
            let result = match action {
                Action::Activate(id) => app.activate(id),
                Action::Input(id, text) => {
                    self.reveal_focus = true;
                    app.input(id, text)
                }
            };
            if let Err(error) = result {
                self.error = Some(error);
                event_loop.exit();
                return;
            }
            if let Some(rank) = rank
                && !app
                    .focused
                    .and_then(|id| app.scene.node(id))
                    .is_some_and(focusable)
            {
                // Move to the control that took the removed control's tab position,
                // or the last control if it was at the end.
                app.focused = app
                    .scene
                    .nodes
                    .iter()
                    .filter(|node| focusable(node))
                    .nth(rank)
                    .or_else(|| app.scene.nodes.iter().rfind(|node| focusable(node)))
                    .map(|node| node.id);
                self.reveal_focus = true;
            }
            redraw = true;
        }
        if redraw || previous != (app.hovered, app.focused, app.pressed) {
            self.ime.sync(window, app, self.active);
            window.request_redraw();
        }
    }
}

fn control_at(app: &App, position: PhysicalPosition<f64>) -> Option<NodeId> {
    app.painter
        .hit(position.x, position.y)
        .filter(|&id| app.scene.node(id).is_some_and(focusable))
}

fn tab(app: &mut App, reverse: bool) {
    let nodes = &app.scene.nodes;
    let index = app
        .focused
        .and_then(|id| nodes.iter().position(|node| node.id == id));
    let next = if reverse {
        let (before, after) = nodes.split_at(index.unwrap_or(nodes.len()));
        before
            .iter()
            .rev()
            .chain(after.iter().rev())
            .find(|node| focusable(node))
    } else {
        let (before, after) = nodes.split_at(index.map_or(0, |i| i + 1));
        after.iter().chain(before).find(|node| focusable(node))
    };
    app.focused = next.map(|node| node.id);
}

fn keyboard_action(node: &Node, event: &KeyEvent, modifiers: ModifiersState) -> Option<Action> {
    let key = event.logical_key.as_ref();
    let button_space = node.kind == Kind::Button && key == Key::Character(" ");
    if key == Key::Named(NamedKey::Enter) || button_space {
        return (!event.repeat && node.click.is_some()).then_some(Action::Activate(node.id));
    }

    // Ctrl and Super keyboard shortcuts are not text. Keep AltGr (reported as
    // Ctrl+Alt on some keyboards) and macOS Option available for text entry.
    if node.input.is_none()
        || modifiers.meta_key()
        || (modifiers.control_key() && !modifiers.alt_key())
    {
        return None;
    }
    if key == Key::Named(NamedKey::Backspace) {
        let (end, _) = node.text.grapheme_indices(true).next_back()?;
        return Some(Action::Input(node.id, node.text[..end].to_owned()));
    }
    append_text(node, event.text.as_ref()?)
}

fn append_text(node: &Node, text: &str) -> Option<Action> {
    if node.input.is_none() || !text.chars().any(|c| !c.is_control()) {
        return None;
    }
    let mut value = String::with_capacity(node.text.len() + text.len());
    value.push_str(&node.text);
    value.extend(text.chars().filter(|c| !c.is_control()));
    Some(Action::Input(node.id, value))
}
