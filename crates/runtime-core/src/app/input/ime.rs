use super::editor::{Edit, Editor, Mode};
use super::{CompositionEvent, Host, HostAction, Input, SurroundingText, TextInputState};
use crate::app::AppBackend;
use crate::app::{App, NodeId};
use anyhow::Result;
use kurbo::Rect;

#[derive(Default)]
pub struct ImeState {
    pub field: Option<NodeId>,
    mode: Option<Mode>,
    area: Option<Rect>,
    context: Option<(u64, usize, usize)>,
    ready: bool,
}

impl Input {
    pub fn sync_ime(&mut self, app: &mut App<impl AppBackend>, host: &dyn Host) {
        let field = app.focused.filter(|_| self.active).and_then(|id| {
            let node = app.scene.node(id)?;
            node.input.as_ref()?;
            let editor = self.editors.get(&id)?;
            Some((id, Mode::from(node.attrs.mode.as_str()), editor))
        });
        self.ime.sync(app, host, field);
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
                return Ok(app.painter.clear_preedit());
            }
            _ => {}
        }
        let Some(id) = self.ime.field.filter(|id| {
            self.ime.ready
                && app.focused == Some(*id)
                && app.scene.node(*id).is_some_and(|node| node.input.is_some())
        }) else {
            return Ok(false);
        };
        match event {
            CompositionEvent::Preedit(text, cursor) => {
                if app.dispatch(id, "ime_preedit", &text)?
                    || app.focused != Some(id)
                    || app.scene.node(id).is_none_or(|node| {
                        self.editors.get(&id).is_none_or(|e| e.text() != node.text)
                    })
                {
                    app.painter.clear_preedit();
                } else {
                    self.sync_editor(app, id);
                    app.painter
                        .set_preedit(id, text, cursor.map(|(_, end)| end));
                    self.reveal = true;
                }
            }
            CompositionEvent::Commit(text) => {
                app.painter.clear_preedit();
                if !app.dispatch(id, "ime_commit", &text)? {
                    self.edit(app, id, |editor, mode| {
                        editor.insert(&text, mode, Edit::Separate)
                    })?;
                }
            }
            CompositionEvent::DeleteSurrounding {
                before_bytes,
                after_bytes,
            } => {
                self.edit(app, id, |editor, mode| {
                    editor.delete_surrounding(before_bytes, after_bytes, mode)
                })?;
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
}

pub fn cursor_area(app: &App<impl AppBackend>, id: NodeId) -> Option<Rect> {
    app.painter
        .caret_rect(id)
        .or_else(|| app.painter.visible_rect(id))
}

impl ImeState {
    pub fn reset(&mut self, app: &mut App<impl AppBackend>, host: &dyn Host) {
        app.painter.clear_preedit();
        if self.field.take().is_some() {
            host.emit(HostAction::DisableTextInput);
        }
        self.mode = None;
        self.area = None;
        self.context = None;
        self.ready = false;
    }

    fn sync(
        &mut self,
        app: &mut App<impl AppBackend>,
        host: &dyn Host,
        field: Option<(NodeId, Mode, &Editor)>,
    ) {
        let Some((id, mode, editor)) = field else {
            if self.field.is_some() {
                self.reset(app, host);
            }
            return;
        };
        let area = cursor_area(app, id);
        let (anchor, caret) = editor.selection();
        let context = (mode != Mode::Password).then(|| (editor.revision(), anchor, caret));
        let enable = self.field != Some(id) || self.mode != Some(mode);
        if enable {
            self.reset(app, host);
        }
        let area_changed = enable || self.area != area;
        let context_changed = self.context != context;
        if area_changed || context_changed {
            host.emit(HostAction::SyncTextInput(TextInputState {
                enable: enable.then_some(mode),
                area: area_changed.then_some(area.unwrap_or(Rect::ZERO)),
                surrounding: (context_changed && context.is_some())
                    .then(|| ime_context(editor.text(), anchor, caret)),
            }));
        }
        self.field = Some(id);
        self.mode = Some(mode);
        self.area = area;
        self.context = context;
    }
}

pub fn ime_context(text: &str, anchor: usize, caret: usize) -> SurroundingText {
    // Keep the excerpt strictly below the 4000-byte protocol limit.
    let limit = 3999;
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
