use super::super::editor::{Edit, Editor, Mode, Move};
use super::super::focus;
use super::super::pointer::Position;
use super::pointer::{context_menu, pointer_data};
use super::{Input, activate, has_handler, prepare_pointer};
use crate::app::{App, NodeId, Scene};
use anyhow::Result;
use std::collections::HashMap;
use winit::event::{ElementState, KeyEvent};
use winit::keyboard::{Key, KeyLocation, ModifiersState, NamedKey, NativeKeyCode, PhysicalKey};
use winit::window::Window;

#[derive(Default)]
pub(super) enum Clipboard {
    #[default]
    Unopened,
    System(arboard::Clipboard),
    Memory(Option<String>),
}

impl Clipboard {
    fn open(&mut self) -> &mut Self {
        if matches!(self, Self::Unopened) {
            match arboard::Clipboard::new() {
                Ok(clipboard) => *self = Self::System(clipboard),
                Err(error) => eprintln!("Clipboard unavailable: {error}"),
            }
        }
        self
    }

    fn write(&mut self, text: String) -> bool {
        match self.open() {
            Self::System(clipboard) => clipboard.set_text(text).is_ok(),
            Self::Memory(value) => {
                *value = Some(text);
                true
            }
            Self::Unopened => false,
        }
    }

    fn read(&mut self) -> Option<String> {
        match self.open() {
            Self::System(clipboard) => clipboard.get_text().ok(),
            Self::Memory(value) => value.clone(),
            Self::Unopened => None,
        }
    }
}

impl Input {
    pub(in crate::app) fn press(&mut self, app: &mut App, mut key: &str) -> Result<()> {
        let mut modifiers = ModifiersState::empty();
        while let Some((prefix, rest)) = key.split_once('+') {
            modifiers |= match prefix {
                "Ctrl" => ModifiersState::CONTROL,
                "Alt" => ModifiersState::ALT,
                "Shift" => ModifiersState::SHIFT,
                "Meta" => ModifiersState::META,
                _ => break,
            };
            key = rest;
        }
        let key = if key == "Space" { " " } else { key };
        let logical_key: Key = key
            .parse::<NamedKey>()
            .map(Key::Named)
            .unwrap_or_else(|_| Key::Character(key.into()));
        let mut event = KeyEvent {
            physical_key: PhysicalKey::Unidentified(NativeKeyCode::Unidentified),
            text: match &logical_key {
                Key::Character(text) => Some(text.clone()),
                _ => None,
            },
            key_without_modifiers: logical_key.clone(),
            logical_key,
            location: KeyLocation::Standard,
            state: ElementState::Pressed,
            repeat: false,
            text_with_all_modifiers: None,
        };
        self.modifiers = modifiers;
        self.key(app, None, &event)?;
        self.settle_headless(app)?;
        event.state = ElementState::Released;
        self.key(app, None, &event)?;
        self.modifiers = ModifiersState::empty();
        self.settle_headless(app)
    }

    pub(super) fn key(
        &mut self,
        app: &mut App,
        window: Option<&dyn Window>,
        event: &KeyEvent,
    ) -> Result<bool> {
        let (active, modifiers) = self
            .playback
            .as_ref()
            .map_or((self.active, self.modifiers), |playback| {
                (playback.active, playback.modifiers)
            });
        if !active {
            return Ok(false);
        }
        let pressed = event.state == ElementState::Pressed;
        if let Some(index) = self
            .intercepted
            .iter()
            .position(|key| *key == event.physical_key)
        {
            if !pressed {
                self.intercepted.swap_remove(index);
            }
            return Ok(false);
        }
        let paused = app.tools.paused();
        if !pressed {
            if !paused
                && let Some(id) = app.focused.or_else(|| key_target(&app.scene))
                && has_handler(&app.scene, id, "key_up")
            {
                let chord = chord(event.key_without_modifiers.as_ref(), modifiers);
                app.dispatch(id, "key_up", &chord)?;
                return Ok(true);
            }
            return Ok(false);
        }
        let chord = chord(event.key_without_modifiers.as_ref(), modifiers);
        if !event.repeat {
            if chord == "Escape"
                && !paused
                && (self.scrollbar_drag.is_some() || !self.pointer.pressed.is_empty())
            {
                self.intercepted.push(event.physical_key);
                self.cancel_pointer(app, window.map_or(1.0, Window::scale_factor))?;
                return Ok(true);
            }
            if matches!(
                chord.as_str(),
                "F12" | "F11" | "F10" | "F9" | "F8" | "F7" | "F6" | "Escape"
            ) && app.debug_key(&chord)?
            {
                self.intercepted.push(event.physical_key);
                return Ok(true);
            }
        }
        if paused {
            self.intercepted.push(event.physical_key);
            return Ok(false);
        }
        app.painter.set_focus_visible(true);
        if let Some(id) = app.focused.or_else(|| key_target(&app.scene))
            && (app.dispatch(id, "key_down", &chord)?
                || (event.repeat && app.dispatch(id, "key_repeat", &chord)?))
        {
            return Ok(true);
        }
        if !app.painter.is_composing() {
            app.event("key", &chord)?;
            self.default_key(app, window, event)?;
        }
        Ok(true)
    }

    fn default_key(
        &mut self,
        app: &mut App,
        window: Option<&dyn Window>,
        event: &KeyEvent,
    ) -> Result<()> {
        let scale = || window.map_or(1.0, Window::scale_factor);
        let key = event.logical_key.as_ref();
        if key == Key::Named(NamedKey::Tab)
            && !self.modifiers.control_key()
            && !self.modifiers.alt_key()
            && !self.modifiers.meta_key()
        {
            let next = focus::tab(
                &app.scene,
                &app.painter,
                app.focused,
                self.modifiers.shift_key(),
            );
            self.request_focus(app, next);
            return Ok(());
        }
        let focused = app.focused.filter(|&id| !app.scene.blocked(id));
        let Some(id) = focused
            .or_else(|| key_target(&app.scene))
            .filter(|&id| !app.scene.blocked(id))
        else {
            return Ok(());
        };
        let node = app.scene.node(id).unwrap();
        let has_selection = focused.is_some() && node.supports_selection();
        if !event.repeat
            && (key == Key::Named(NamedKey::ContextMenu)
                || (key == Key::Named(NamedKey::F10) && self.modifiers.shift_key()))
        {
            prepare_pointer(app, window, self.active);
            let (x, y) = app.painter.center(id);
            context_menu(app, id, Position::new(x, y), scale())?;
            return Ok(());
        }
        if has_selection {
            if node.input.is_some()
                && key == Key::Named(NamedKey::Enter)
                && Mode::from(node.attrs.mode.as_str()) != Mode::Multiline
            {
                if !event.repeat {
                    activate(app, id, "submit", "")?;
                }
            } else {
                self.editor_key(app, window, id, event)?;
            }
        } else if focused.is_some()
            && !event.repeat
            && focus::can_activate(node)
            && (key == Key::Named(NamedKey::Enter) || key == Key::Character(" "))
            && !self.modifiers.control_key()
            && !self.modifiers.alt_key()
            && !self.modifiers.meta_key()
        {
            prepare_pointer(app, window, self.active);
            let (x, y) = app.painter.center(id);
            let data = pointer_data(app, id, Position::new(x, y), scale());
            activate(app, id, "click", &data)?;
        } else {
            let line = 40.0 * scale();
            let page = f64::from(window.map_or(app.size.1, |w| w.surface_size().height)) * 0.9;
            let (dx, dy) = match key {
                Key::Named(NamedKey::ArrowUp) => (0.0, -line),
                Key::Named(NamedKey::ArrowDown) => (0.0, line),
                Key::Named(NamedKey::ArrowLeft) => (-line, 0.0),
                Key::Named(NamedKey::ArrowRight) => (line, 0.0),
                Key::Named(NamedKey::PageUp) => (0.0, -page),
                Key::Named(NamedKey::PageDown) => (0.0, page),
                _ => return Ok(()),
            };
            prepare_pointer(app, window, self.active);
            let Some(visible) = app.painter.visible_rect(id) else {
                return Ok(());
            };
            let center = visible.center();
            if app.painter.scroll_xy_at(center.x, center.y, dx, dy) {
                self.reveal = false;
            }
        }
        Ok(())
    }

    fn editor_key(
        &mut self,
        app: &mut App,
        window: Option<&dyn Window>,
        id: NodeId,
        event: &KeyEvent,
    ) -> Result<()> {
        let modifiers = self.modifiers;
        let extend = modifiers.shift_key();
        let alt_graph = modifiers.control_key() && modifiers.alt_key() && !modifiers.meta_key();
        let mac = cfg!(target_os = "macos") && window.is_some();
        let primary = if mac {
            modifiers.meta_key()
        } else {
            modifiers.control_key() && !alt_graph
        };
        let word = if mac { modifiers.alt_key() } else { primary };
        let read_only = app.scene.node(id).unwrap().selectable();
        let key = event.logical_key.as_ref();
        if primary {
            match event.key_without_modifiers.as_ref() {
                Key::Character("a" | "A") => {
                    return self
                        .edit(app, id, |editor, _| {
                            editor.select_all();
                            false
                        })
                        .map(|_| ());
                }
                Key::Character("c" | "C" | "x" | "X") => {
                    let cut = matches!(
                        event.key_without_modifiers.as_ref(),
                        Key::Character("x" | "X")
                    );
                    if cut && read_only {
                        return Ok(());
                    }
                    let selected = editor(&mut self.editors, app, id)
                        .filter(|(editor, mode)| {
                            *mode != Mode::Password && !editor.selected_text().is_empty()
                        })
                        .map(|(editor, _)| editor.selected_text().to_owned());
                    if let Some(selected) = selected
                        && self.clipboard.write(selected)
                        && cut
                    {
                        self.edit(app, id, Editor::cut_selection)?;
                    }
                    return Ok(());
                }
                Key::Character("v" | "V") if !read_only => {
                    if let Some(text) = self.clipboard.read() {
                        self.edit(app, id, |editor, mode| {
                            editor.insert(&text, mode, Edit::Separate)
                        })?;
                    }
                    return Ok(());
                }
                Key::Character("z" | "Z" | "y" | "Y") if !read_only => {
                    let redo = extend
                        || matches!(
                            event.key_without_modifiers.as_ref(),
                            Key::Character("y" | "Y")
                        );
                    self.edit(app, id, |editor, _| editor.history(redo))?;
                    return Ok(());
                }
                _ => {}
            }
        }
        let movement = match key {
            Key::Named(NamedKey::ArrowLeft) if primary && mac => Some(Move::Start),
            Key::Named(NamedKey::ArrowRight) if primary && mac => Some(Move::End),
            Key::Named(NamedKey::ArrowLeft) => Some(if word {
                Move::PreviousWord
            } else {
                Move::Previous
            }),
            Key::Named(NamedKey::ArrowRight) => {
                Some(if word { Move::NextWord } else { Move::Next })
            }
            Key::Named(NamedKey::ArrowUp) if primary && mac => Some(Move::DocumentStart),
            Key::Named(NamedKey::ArrowDown) if primary && mac => Some(Move::DocumentEnd),
            Key::Named(NamedKey::ArrowUp) => Some(Move::Line(-1)),
            Key::Named(NamedKey::ArrowDown) => Some(Move::Line(1)),
            Key::Named(NamedKey::Home) => Some(if primary {
                Move::DocumentStart
            } else {
                Move::Start
            }),
            Key::Named(NamedKey::End) => Some(if primary {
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
                    prepare_pointer(app, window, self.active);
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
            return Ok(());
        } else if key == Key::Named(NamedKey::Backspace) || key == Key::Named(NamedKey::Delete) {
            self.edit(app, id, |editor, mode| {
                editor.delete(key == Key::Named(NamedKey::Backspace), word, mode)
            })?;
        } else if !primary && !modifiers.meta_key() && (!modifiers.control_key() || alt_graph) {
            if key == Key::Named(NamedKey::Enter) {
                self.edit(app, id, |editor, mode| {
                    editor.insert("\n", mode, Edit::Separate)
                })?;
            } else if let Some(text) = event.text.as_deref() {
                self.edit(app, id, |editor, mode| {
                    editor.insert(text, mode, Edit::Typing)
                })?;
            }
        }
        Ok(())
    }

    pub(super) fn edit(
        &mut self,
        app: &mut App,
        id: NodeId,
        update: impl FnOnce(&mut Editor, Mode) -> bool,
    ) -> Result<bool> {
        if app.tools.paused() || app.scene.blocked(id) {
            return Ok(false);
        }
        let Some((editor, mode)) = editor(&mut self.editors, app, id) else {
            return Ok(false);
        };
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

    pub(super) fn sync_editor(&mut self, app: &mut App, id: NodeId) {
        if let Some((editor, _)) = editor(&mut self.editors, app, id) {
            let (anchor, caret) = editor.selection();
            app.painter.set_selection(id, anchor, caret);
        }
    }
}

pub(super) fn editor<'a>(
    editors: &'a mut HashMap<NodeId, Editor>,
    app: &mut App,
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
        .modal
        .or_else(|| (!scene.nodes.is_empty()).then_some(0))
        .map(|index| scene.nodes[index].id)
}

fn chord(key: Key<&str>, modifiers: ModifiersState) -> String {
    let mut data = String::new();
    let named = if let Key::Named(named) = key {
        Some(named)
    } else {
        None
    };
    if modifiers.control_key() && named != Some(NamedKey::Control) {
        data.push_str("Ctrl+");
    }
    if modifiers.alt_key() && !matches!(named, Some(NamedKey::Alt | NamedKey::AltGraph)) {
        data.push_str("Alt+");
    }
    if modifiers.shift_key() && named != Some(NamedKey::Shift) {
        data.push_str("Shift+");
    }
    if modifiers.meta_key() && named != Some(NamedKey::Meta) {
        data.push_str("Meta+");
    }
    match key {
        Key::Character(" ") => data.push_str("Space"),
        Key::Character(value) => {
            if modifiers.intersects(ModifiersState::CONTROL | ModifiersState::META)
                && let [letter] = value.as_bytes()
                && letter.is_ascii_uppercase()
            {
                data.push(char::from(letter.to_ascii_lowercase()));
            } else {
                data.push_str(value);
            }
        }
        Key::Named(key) => {
            use std::fmt::Write as _;
            let _ = write!(&mut data, "{key:?}");
        }
        Key::Dead(_) => data.push_str("Dead"),
        Key::Unidentified(_) => data.push_str("Unidentified"),
    }
    data
}
