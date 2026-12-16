use super::editor::{EditorClient, Mode};
use super::{CompositionEvent, Host, HostAction, Input, SurroundingText, TextInputState};
use crate::app::AppBackend;
use crate::app::{App, NodeId};
use crate::{MountToken, Preedit, SurfaceGeometry, TextClient};
use anyhow::Result;
use kurbo::Rect;

#[derive(Default)]
pub struct ImeState {
    pub field: Option<NodeId>,
    mode: Option<Mode>,
    area: Option<Rect>,
    context: Option<(u64, usize, usize)>,
    ready: bool,
    token: Option<MountToken>,
    pub(super) composing: bool,
}

impl Input {
    pub fn sync_ime(&mut self, app: &mut App<impl AppBackend>, host: &dyn Host) {
        let Some(id) = app.focused.filter(|&id| {
            self.active && !app.scene.blocked(id) && !app.painter.is_overlay_hidden(id)
        }) else {
            self.ime.reset(app, host);
            return;
        };
        let private = crate::app::access::is_private(&app.scene, id);
        let surface = app.interactive_surface(id);
        if self.ime.field != Some(id) || self.ime.token != surface.map(|s| s.0) {
            self.ime.reset(app, host);
        }
        if let Some((token, g)) = surface
            && let Some(client) = app.effects.surfaces.text_client(token)
        {
            let composing = self.ime.composing;
            self.ime.sync(host, id, client, Some((token, g)), private);
            if composing && !self.ime.composing {
                app.effects.surfaces.composition(token, false);
                app.painter.clear_preedit();
            }
        } else if let Some(node) = app.scene.node(id)
            && node.input.is_some()
            && let Some(editor) = self.editors.get_mut(&id)
        {
            let mut client = EditorClient {
                editor,
                painter: &mut app.painter,
                id,
                mode: Mode::from(node.attrs.mode.as_str()),
                changed: false,
            };
            self.ime.sync(host, id, &mut client, None, private);
        } else {
            self.ime.reset(app, host);
        }
    }

    pub fn ime_event(
        &mut self,
        app: &mut App<impl AppBackend>,
        event: CompositionEvent,
    ) -> Result<bool> {
        match event {
            CompositionEvent::Enabled => {
                self.ime.ready = self.ime.field.is_some();
                return Ok(false);
            }
            CompositionEvent::Disabled => {
                self.ime.ready = false;
                self.ime.composing = false;
                if let Some(token) = self.ime.token {
                    app.effects.surfaces.composition(token, false);
                    if let Some(c) = app.effects.surfaces.text_client(token) {
                        c.cancel_composition();
                    }
                    return Ok(true);
                }
                return Ok(app.painter.clear_preedit());
            }
            _ => {}
        }
        let Some(id) = self.ime.field.filter(|id| {
            self.active && self.ime.ready && app.focused == Some(*id) && !app.scene.blocked(*id)
        }) else {
            return Ok(false);
        };
        let composing = match &event {
            CompositionEvent::Preedit(text, _) => !text.is_empty(),
            CompositionEvent::Commit(_) => false,
            _ => self.ime.composing,
        };
        if let Some(token) = self.ime.token {
            if app.interactive_surface(id).map(|s| s.0) != Some(token) {
                return Ok(false);
            }
            let Some(client) = app.effects.surfaces.text_client(token) else {
                return Ok(false);
            };
            deliver(client, &event);
            app.effects.surfaces.composition(token, composing);
            self.ime.composing = composing;
            return Ok(true);
        }
        if app.scene.node(id).is_none_or(|n| n.input.is_none()) {
            return Ok(false);
        }
        let prevented = match &event {
            CompositionEvent::Preedit(text, _) => app.dispatch(id, "ime_preedit", text)?,
            CompositionEvent::Commit(text) => app.dispatch(id, "ime_commit", text)?,
            _ => false,
        };
        if prevented
            || app.focused != Some(id)
            || app.scene.node(id).is_none_or(|node| {
                node.input.is_none()
                    || matches!(event, CompositionEvent::Preedit(..))
                        && self.editors.get(&id).is_none_or(|e| e.text() != node.text)
            })
        {
            app.painter.clear_preedit();
            self.ime.composing = false;
            return Ok(true);
        }
        let Some((editor, mode)) = super::keyboard::editor(&mut self.editors, app, id) else {
            return Ok(false);
        };
        let mut client = EditorClient {
            editor,
            mode,
            id,
            painter: &mut app.painter,
            changed: false,
        };
        deliver(&mut client, &event);
        self.ime.composing = composing;
        if client.changed {
            let value = client.editor.emitted();
            self.reveal = true;
            app.input(id, value)?;
        } else if composing {
            self.reveal = true;
        }
        self.sync_editor(app, id);
        Ok(true)
    }
}

fn deliver(client: &mut dyn TextClient, event: &CompositionEvent) {
    match event {
        CompositionEvent::Preedit(text, cursor) => client.preedit(Preedit {
            text,
            cursor: cursor.map(|(a, b)| (text.floor_char_boundary(a), text.floor_char_boundary(b))),
        }),
        CompositionEvent::Commit(text) => client.commit(text),
        CompositionEvent::DeleteSurrounding {
            before_bytes,
            after_bytes,
        } => client.delete_surrounding(*before_bytes, *after_bytes),
        CompositionEvent::Enabled | CompositionEvent::Disabled => unreachable!(),
    }
}

pub fn cursor_area(app: &App<impl AppBackend>, id: NodeId) -> Option<Rect> {
    app.painter
        .caret_rect(id)
        .or_else(|| app.painter.visible_rect(id))
}

impl ImeState {
    pub fn reset(&mut self, app: &mut App<impl AppBackend>, host: &dyn Host) {
        if self.field.is_some() {
            app.painter.clear_preedit();
            host.emit(HostAction::DisableTextInput);
        }
        *self = Self::default();
    }

    fn sync(
        &mut self,
        host: &dyn Host,
        id: NodeId,
        client: &mut dyn TextClient,
        surface: Option<(MountToken, SurfaceGeometry)>,
        private: bool,
    ) {
        let mut snapshot = client.snapshot();
        let token = surface.map(|s| s.0);
        let mode = if private || snapshot.private {
            Mode::Password
        } else {
            snapshot.mode
        };
        let enable = self.field != Some(id) || self.token != token || self.mode != Some(mode);
        if enable && self.field.is_some() {
            if self.composing {
                client.cancel_composition();
                self.composing = false;
                snapshot = client.snapshot();
            }
            host.emit(HostAction::DisableTextInput);
            self.ready = false;
        }
        let rect = client.caret_rect();
        let area = Some(match surface {
            Some((_, g)) if rect.is_finite() => g
                .local_to_window
                .transform_rect_bbox(rect)
                .intersect(g.visible_clip),
            Some(_) => Rect::ZERO,
            None => rect,
        });
        let (anchor, caret) = (snapshot.anchor, snapshot.caret);
        let context = (mode != Mode::Password).then_some((snapshot.revision, anchor, caret));
        let area_changed = enable || self.area != area;
        let context_changed = enable || self.context != context;
        if area_changed || context_changed {
            host.emit(HostAction::SyncTextInput(TextInputState {
                client: (id, token),
                enable: enable.then_some(mode),
                area: area_changed.then_some(area.unwrap_or(Rect::ZERO)),
                surrounding: (context_changed && context.is_some())
                    .then(|| ime_context(snapshot.text, anchor, caret)),
            }));
        }
        self.field = Some(id);
        self.token = token;
        self.mode = Some(mode);
        self.area = area;
        self.context = context;
    }
}

pub fn ime_context(text: &str, anchor: usize, caret: usize) -> SurroundingText {
    // Keep the excerpt strictly below the 4000-byte protocol limit.
    let limit = 3999;
    let anchor = text.floor_char_boundary(anchor);
    let caret = text.floor_char_boundary(caret);
    let selection = caret.abs_diff(anchor);
    if selection > limit {
        return SurroundingText {
            text: String::new(),
            caret: 0,
            anchor: 0,
        };
    }
    let start = text.ceil_char_boundary(anchor.min(caret).saturating_sub((limit - selection) / 2));
    let end = text.floor_char_boundary(start.saturating_add(limit));
    SurroundingText {
        text: text[start..end].to_owned(),
        caret: caret - start,
        anchor: anchor - start,
    }
}
