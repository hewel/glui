use super::editor::{Edit, Editor, Mode, Move};
use super::focus;
use super::pointer::{context_menu, pointer_data};
use super::state::Position;
use super::{EditCommand, ElementState, EventOutcome, Host, Key, KeyCode, KeyEvent, Modifiers};
use super::{Input, activate, has_handler_for, prepare_pointer};
use crate::app::AppBackend;
use crate::app::events::DispatchOutcome;
use crate::app::{App, NodeId, Scene};
use crate::{MountToken, SurfaceKey};
use anyhow::Result;
use std::collections::HashMap;

#[derive(Clone, Copy)]
pub(super) enum Owner {
    Runtime,
    Ime,
    Modal,
    App(Option<NodeId>, Option<MountToken>),
    Surface(MountToken),
}

macro_rules! recognize_names {
     ($($name:ident)*) => {
         fn named(key:&str)->bool {matches!(key,$(stringify!($name))|*)}
     };
 }
super::named_keys!(recognize_names);

pub trait Clipboard {
    fn write(&mut self, text: String) -> bool;
    fn read(&mut self) -> Option<String>;
}

impl Clipboard for Option<String> {
    fn write(&mut self, text: String) -> bool {
        *self = Some(text);
        true
    }
    fn read(&mut self) -> Option<String> {
        self.clone()
    }
}

pub enum Backend {
    // The host handles shortcuts and dispatches Cut only after writing the selection.
    HostManaged,
    Memory(Option<String>),
    External(Box<dyn Clipboard>),
}
impl Default for Backend {
    fn default() -> Self {
        Self::Memory(None)
    }
}
impl Backend {
    fn backend(&mut self) -> Option<&mut dyn Clipboard> {
        match self {
            Self::HostManaged => None,
            Self::Memory(value) => Some(value),
            Self::External(backend) => Some(backend.as_mut()),
        }
    }
}

impl Input {
    pub fn edit_command(
        &mut self,
        app: &mut App<impl AppBackend>,
        command: EditCommand,
    ) -> Result<EventOutcome> {
        let Some(id) = app
            .focused
            .filter(|&id| self.active && !app.scene.blocked(id))
        else {
            return Ok(EventOutcome::default());
        };
        let Some(node) = app.scene.node(id).filter(|node| node.supports_selection()) else {
            return Ok(EventOutcome::default());
        };
        if node.selectable() && !matches!(command, EditCommand::Copy) {
            return Ok(EventOutcome::default());
        }
        let changed = match command {
            EditCommand::Paste(text) => self.edit(app, id, |editor, mode| {
                editor.insert(&text, mode, Edit::Separate)
            })?,
            EditCommand::Copy | EditCommand::Cut => {
                if matches!(self.clipboard, Backend::HostManaged)
                    && crate::app::access::is_private(&app.scene, id)
                {
                    return Ok(EventOutcome::new(false, true));
                }
                let selected =
                    if matches!(command, EditCommand::Copy) && self.text_selection.is_some() {
                        self.selected_text(app).map(|text| text.into_owned())
                    } else {
                        editor(&mut self.editors, app, id)
                            .filter(|(editor, mode)| {
                                *mode != Mode::Password && !editor.selected_text().is_empty()
                            })
                            .map(|(editor, _)| editor.selected_text().to_owned())
                    };
                if let Some(text) = selected
                    && self
                        .clipboard
                        .backend()
                        .is_none_or(|backend| backend.write(text))
                    && matches!(command, EditCommand::Cut)
                {
                    self.edit(app, id, Editor::cut_selection)?
                } else {
                    false
                }
            }
        };
        Ok(EventOutcome::new(changed, true))
    }
    pub fn press(&mut self, app: &mut App<impl AppBackend>, mut key: &str) -> Result<()> {
        let mut modifiers = Modifiers::default();
        while let Some((prefix, rest)) = key.split_once('+') {
            match prefix {
                "Ctrl" => modifiers.control = true,
                "Alt" => modifiers.alt = true,
                "Shift" => modifiers.shift = true,
                "Meta" => modifiers.meta = true,
                _ => break,
            }
            key = rest;
        }
        let key = if key == "Space" { " " } else { key };
        let logical_key = if key == "Dead" {
            Key::Dead(None)
        } else if named(key) {
            Key::Named(key)
        } else {
            Key::Character(key)
        };
        let mut event = KeyEvent {
            physical_key: KeyCode(0),
            logical_key,
            key_without_modifiers: logical_key,
            location: super::KeyLocation::Unknown,
            text_with_all_modifiers: None,
            text: matches!(logical_key, Key::Character(_)).then_some(key),
            state: ElementState::Pressed,
            repeat: false,
        };
        self.update_modifiers(app, modifiers, Default::default());
        self.key(app, None, &event)?;
        self.settle_headless(app)?;
        event.state = ElementState::Released;
        self.key(app, None, &event)?;
        self.update_modifiers(app, Modifiers::default(), Default::default());
        self.settle_headless(app)
    }

    pub fn key(
        &mut self,
        app: &mut App<impl AppBackend>,
        host: Option<&dyn Host>,
        event: &KeyEvent,
    ) -> Result<EventOutcome> {
        self.route_key(app, host, event, None, event.text)
    }

    pub(super) fn route_key(
        &mut self,
        app: &mut App<impl AppBackend>,
        host: Option<&dyn Host>,
        event: &KeyEvent,
        code: Option<&str>,
        text: Option<&str>,
    ) -> Result<EventOutcome> {
        let (active, modifiers, modifier_details) = self.playback.as_ref().map_or(
            (self.active, self.modifiers, self.modifier_details),
            |playback| {
                (
                    playback.active,
                    playback.modifiers,
                    playback.modifier_details,
                )
            },
        );
        if !active {
            return Ok(EventOutcome::default());
        }
        let pressed = event.state == ElementState::Pressed;
        let paused = app.tools.paused();
        let raw = SurfaceKey {
            physical_key: event.physical_key,
            logical_key: event.logical_key,
            key_without_modifiers: event.key_without_modifiers,
            location: event.location,
            text_with_all_modifiers: event.text_with_all_modifiers,
            modifier_details,
            code,
            text,
            modifiers,
            repeat: event.repeat,
            state: event.state,
        };
        let index = self
            .owners
            .iter()
            .position(|(key, _)| *key == event.physical_key);
        let target = app.focused.or_else(|| key_target(&app.scene));
        let token = target.and_then(|id| app.surface_token(id));
        if !pressed || event.repeat {
            let Some(i) = index else {
                return Ok(EventOutcome::new(false, true));
            };
            let owner = if pressed {
                self.owners[i].1
            } else {
                self.owners.swap_remove(i).1
            };
            match owner {
                Owner::Surface(t) if !paused => {
                    if pressed && event.repeat && (app.painter.is_composing() || self.ime.composing)
                    {
                        return Ok(EventOutcome::default());
                    }
                    // The initial press owns the sequence even if its target is gone.
                    return Ok(EventOutcome::new(app.surface_key(t, raw), true));
                }
                Owner::App(id, original)
                    if !paused
                        && original == id.and_then(|id| app.surface_token(id))
                        && id.is_none_or(|id| {
                            !app.scene.blocked(id) && !app.painter.is_overlay_hidden(id)
                        }) =>
                {
                    if !pressed {
                        let chord = chord(event.key_without_modifiers, modifiers);
                        if let Some(id) = id
                            && has_handler_for(&app.scene, id, "key_up", Some(&chord))
                        {
                            app.dispatch(id, "key_up", &chord)?;
                            return Ok(EventOutcome::new(true, true));
                        }
                        return Ok(EventOutcome::default());
                    }
                    if target != id {
                        return Ok(EventOutcome::new(false, true));
                    }
                }
                Owner::Ime => return Ok(EventOutcome::default()),
                _ => return Ok(EventOutcome::new(false, true)),
            }
        }
        let chord = chord(event.key_without_modifiers, modifiers);
        if !event.repeat {
            if let Some(i) = index {
                self.owners.swap_remove(i);
            }
            self.owners.push((event.physical_key, Owner::Runtime));
            if chord == "Escape" {
                self.sync_surface_capture(app);
            }
            if chord == "Escape"
                && !paused
                && (self.scrollbar_drag.is_some()
                    || !self.pointer.pressed.is_empty()
                    || self.surface_capture.is_some())
            {
                self.cancel_pointer(app, host.map_or(1.0, Host::scale_factor))?;
                return Ok(EventOutcome::new(true, true));
            }
            if let Key::Named(key) = event.key_without_modifiers
                && app.debug_chord(key, modifiers)?
            {
                return Ok(EventOutcome::new(true, true));
            }
            if paused {
                return Ok(EventOutcome::default());
            }
            let owner = &mut self.owners.last_mut().unwrap().1;
            if app.painter.is_composing() || self.ime.composing {
                *owner = Owner::Ime;
                return Ok(EventOutcome::default());
            }
            if chord == "Escape"
                && let Some(layer) = app.scene.top_layer(&app.painter)
            {
                *owner = Owner::Modal;
                app.dispatch(app.scene.nodes[layer.root].id, "layer_escape", "")?;
                return Ok(EventOutcome::new(true, true));
            }
            *owner = Owner::App(target, token);
        }
        app.painter.set_focus_visible(true);
        let tab = event.logical_key == Key::Named("Tab")
            && !modifiers.control
            && !modifiers.alt
            && !modifiers.meta;
        let mut removed = None;
        if let Some(id) = target {
            let origin = (tab
                && app.focused.is_some()
                && has_handler_for(&app.scene, id, "key_down", Some(&chord)))
            .then(|| focus::TabOrigin::capture(&app.scene, id));
            let focused = app.focused;
            match app.dispatch_between(id, "key_down", &chord, |app, captured| {
                if event.repeat || focused != Some(id) || token.is_none() {
                    return Ok(false);
                }
                if captured || app.painter.visible_rect(id).is_none() {
                    prepare_pointer(app, host, self.active);
                    if self.settle_focus(app, host)? {
                        prepare_pointer(app, host, self.active);
                    }
                }
                // Capture may have published an entirely different scene at the same ID.
                if app.focused != Some(id) || app.surface_token(id) != token || app.tools.paused() {
                    return Ok(true);
                }
                if let Some((current, _)) = app.interactive_surface(id)
                    && focus::can_focus(&app.scene, &app.painter, id)
                    && app.surface_key(current, raw)
                {
                    self.owners.last_mut().unwrap().1 = Owner::Surface(current);
                    return Ok(true);
                }
                Ok(false)
            })? {
                DispatchOutcome::Continue => {
                    if event.repeat && app.dispatch(id, "key_repeat", &chord)? {
                        return Ok(EventOutcome::new(true, true));
                    }
                }
                DispatchOutcome::TargetGone if origin.is_some() => removed = origin,
                _ => return Ok(EventOutcome::new(true, true)),
            }
        }
        app.event("key", &chord)?;
        if tab {
            let next = match removed {
                Some(origin) => origin.next(&app.scene, &app.painter, modifiers.shift),
                None => focus::tab(&app.scene, &app.painter, app.focused, modifiers.shift),
            };
            self.request_focus(app, next);
            return Ok(EventOutcome::new(true, true));
        }
        Ok(EventOutcome::new(true, self.default_key(app, host, event)?))
    }

    fn default_key(
        &mut self,
        app: &mut App<impl AppBackend>,
        host: Option<&dyn Host>,
        event: &KeyEvent,
    ) -> Result<bool> {
        let scale = || host.map_or(1.0, Host::scale_factor);
        let key = event.logical_key;
        let focused = app.focused.filter(|&id| !app.scene.blocked(id));
        let Some(id) = focused
            .or_else(|| key_target(&app.scene))
            .filter(|&id| !app.scene.blocked(id))
        else {
            return Ok(false);
        };
        let node = app.scene.node(id).unwrap();
        let has_selection = focused.is_some() && node.supports_selection();
        if !event.repeat
            && (key == Key::Named("ContextMenu")
                || (key == Key::Named("F10") && self.modifiers.shift))
        {
            prepare_pointer(app, host, self.active);
            let (x, y) = app.painter.center(id);
            context_menu(app, id, Position::new(x, y), scale())?;
            return Ok(true);
        }
        if has_selection {
            if node.input.is_some()
                && key == Key::Named("Enter")
                && Mode::from(node.attrs.mode.as_str()) != Mode::Multiline
            {
                if !event.repeat {
                    activate(app, id, "submit", "")?;
                }
            } else {
                return self.editor_key(app, host, id, event);
            }
        } else if focused.is_some()
            && !event.repeat
            && focus::can_activate(node)
            && (key == Key::Named("Enter") || key == Key::Character(" "))
            && !self.modifiers.control
            && !self.modifiers.alt
            && !self.modifiers.meta
        {
            prepare_pointer(app, host, self.active);
            let (x, y) = app.painter.center(id);
            let data = pointer_data(app, id, Position::new(x, y), scale());
            activate(app, id, "click", &data)?;
        } else {
            let line = 40.0 * scale();
            let page = f64::from(host.map_or(app.size.1, |w| w.viewport().size.1)) * 0.9;
            let (dx, dy) = match key {
                Key::Named("ArrowUp") => (0.0, -line),
                Key::Named("ArrowDown") => (0.0, line),
                Key::Named("ArrowLeft") => (-line, 0.0),
                Key::Named("ArrowRight") => (line, 0.0),
                Key::Named("PageUp") => (0.0, -page),
                Key::Named("PageDown") => (0.0, page),
                _ => return Ok(false),
            };
            prepare_pointer(app, host, self.active);
            let Some(visible) = app.painter.visible_rect(id) else {
                return Ok(false);
            };
            let center = visible.center();
            if !app.painter.scroll_xy_at(center.x, center.y, dx, dy) {
                return Ok(false);
            }
            self.reveal = false;
        }
        Ok(true)
    }

    fn editor_key(
        &mut self,
        app: &mut App<impl AppBackend>,
        host: Option<&dyn Host>,
        id: NodeId,
        event: &KeyEvent,
    ) -> Result<bool> {
        let modifiers = self.modifiers;
        let extend = modifiers.shift;
        let alt_graph = modifiers.control && modifiers.alt && !modifiers.meta;
        let mac = self.mac;
        let primary = if mac {
            modifiers.meta
        } else {
            modifiers.control && !alt_graph
        };
        let word = if mac { modifiers.alt } else { primary };
        let read_only = app.scene.node(id).unwrap().selectable();
        let key = event.logical_key;
        if primary {
            match event.key_without_modifiers {
                Key::Character("a" | "A") => {
                    return self
                        .edit(app, id, |editor, _| {
                            editor.select_all();
                            false
                        })
                        .map(|_| true);
                }
                Key::Character("c" | "C" | "x" | "X" | "v" | "V") => {
                    let Some(clipboard) = self.clipboard.backend() else {
                        return Ok(false);
                    };
                    let command = match event.key_without_modifiers {
                        Key::Character("x" | "X") => EditCommand::Cut,
                        Key::Character("v" | "V") if !read_only => {
                            let Some(text) = clipboard.read() else {
                                return Ok(true);
                            };
                            EditCommand::Paste(text)
                        }
                        Key::Character("v" | "V") => return Ok(false),
                        _ => EditCommand::Copy,
                    };
                    return Ok(self.edit_command(app, command)?.consumed);
                }
                Key::Character("z" | "Z" | "y" | "Y") if !read_only => {
                    let redo =
                        extend || matches!(event.key_without_modifiers, Key::Character("y" | "Y"));
                    self.edit(app, id, |editor, _| editor.history(redo))?;
                    return Ok(true);
                }
                _ => {}
            }
        }
        let movement = match key {
            Key::Named("ArrowLeft") if primary && mac => Some(Move::Start),
            Key::Named("ArrowRight") if primary && mac => Some(Move::End),
            Key::Named("ArrowLeft") => Some(if word {
                Move::PreviousWord
            } else {
                Move::Previous
            }),
            Key::Named("ArrowRight") => Some(if word { Move::NextWord } else { Move::Next }),
            Key::Named("ArrowUp") if primary && mac => Some(Move::DocumentStart),
            Key::Named("ArrowDown") if primary && mac => Some(Move::DocumentEnd),
            Key::Named("ArrowUp") => Some(Move::Line(-1)),
            Key::Named("ArrowDown") => Some(Move::Line(1)),
            Key::Named("Home") => Some(if primary {
                Move::DocumentStart
            } else {
                Move::Start
            }),
            Key::Named("End") => Some(if primary {
                Move::DocumentEnd
            } else {
                Move::End
            }),
            _ => None,
        };
        if let Some(movement) = movement {
            let visual = match movement {
                Move::DocumentStart | Move::DocumentEnd => None,
                _ => {
                    prepare_pointer(app, host, self.active);
                    self.editors.get(&id).and_then(|editor| {
                        let (direction, word) = match movement {
                            Move::Line(lines) => {
                                let (from, distance) = editor.vertical_target(lines);
                                return app.painter.vertical_text_position(id, from, distance);
                            }
                            Move::Previous => (-1, false),
                            Move::Next => (1, false),
                            Move::PreviousWord => (-1, true),
                            Move::NextWord => (1, true),
                            Move::Start => (-2, false),
                            Move::End => (2, false),
                            Move::DocumentStart | Move::DocumentEnd => unreachable!(),
                        };
                        let (anchor, caret) = editor.selection();
                        app.painter
                            .horizontal_text_position(id, anchor, caret, direction, word, extend)
                    })
                }
            };
            self.reveal = true;
            self.edit(app, id, |editor, _| {
                editor.move_caret(movement, extend, visual);
                false
            })?;
        } else if read_only {
            return Ok(false);
        } else if key == Key::Named("Backspace") || key == Key::Named("Delete") {
            self.edit(app, id, |editor, mode| {
                editor.delete(key == Key::Named("Backspace"), word, mode)
            })?;
        } else if !primary && !modifiers.meta && (!modifiers.control || alt_graph) {
            if key == Key::Named("Enter") {
                self.edit(app, id, |editor, mode| {
                    editor.insert("\n", mode, Edit::Separate)
                })?;
            } else if let Some(text) = event.text {
                self.edit(app, id, |editor, mode| {
                    editor.insert(text, mode, Edit::Typing)
                })?;
            } else {
                return Ok(false);
            }
        } else {
            return Ok(false);
        }
        Ok(true)
    }

    pub fn edit(
        &mut self,
        app: &mut App<impl AppBackend>,
        id: NodeId,
        update: impl FnOnce(&mut Editor, Mode) -> bool,
    ) -> Result<bool> {
        if app.tools.paused() || app.scene.blocked(id) {
            return Ok(false);
        }
        let Some((editor, mode)) = editor(&mut self.editors, app, id) else {
            return Ok(false);
        };
        self.text_selection = None;
        let changed = update(editor, mode);
        let (anchor, caret) = editor.selection();
        app.painter.set_selection(id, anchor, caret);
        if changed {
            self.reveal = true;
            app.input(id, editor.emitted())?;
            self.sync_editor(app, id);
        }
        Ok(changed)
    }

    pub fn sync_editor(&mut self, app: &mut App<impl AppBackend>, id: NodeId) {
        if let Some((editor, _)) = editor(&mut self.editors, app, id) {
            let (anchor, caret) = editor.selection();
            app.painter.set_selection(id, anchor, caret);
        }
    }
}

pub fn editor<'a>(
    editors: &'a mut HashMap<NodeId, Editor>,
    app: &mut App<impl AppBackend>,
    id: NodeId,
) -> Option<(&'a mut Editor, Mode)> {
    let node = app
        .scene
        .node(id)
        .filter(|node| node.supports_selection())?;
    let editor = editors.entry(id).or_insert_with(|| Editor::new(&node.text));
    if editor.sync_from_scene(&node.text) && app.focused == Some(id) {
        app.painter.clear_preedit();
    }
    Some((editor, Mode::from(node.attrs.mode.as_str())))
}

fn key_target(scene: &Scene) -> Option<NodeId> {
    scene
        .layers
        .trap
        .or(scene.modal)
        .or_else(|| (!scene.nodes.is_empty()).then_some(0))
        .map(|index| scene.nodes[index].id)
        .filter(|&id| !scene.blocked(id))
}

fn chord(key: Key<'_>, modifiers: Modifiers) -> String {
    let mut data = String::new();
    let named = if let Key::Named(named) = key {
        Some(named)
    } else {
        None
    };
    if modifiers.control && named != Some("Control") {
        data.push_str("Ctrl+");
    }
    if modifiers.alt && !matches!(named, Some("Alt" | "AltGraph")) {
        data.push_str("Alt+");
    }
    if modifiers.shift && named != Some("Shift") {
        data.push_str("Shift+");
    }
    if modifiers.meta && named != Some("Meta") {
        data.push_str("Meta+");
    }
    match key {
        Key::Character(" ") => data.push_str("Space"),
        Key::Character(value) => {
            if (modifiers.control || modifiers.meta)
                && let [letter] = value.as_bytes()
                && letter.is_ascii_uppercase()
            {
                data.push(char::from(letter.to_ascii_lowercase()));
            } else {
                data.push_str(value);
            }
        }
        Key::Named(key) => data.push_str(key),
        Key::Dead(_) => data.push_str("Dead"),
    }
    data
}
