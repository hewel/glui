use super::super::editor::{Edit, Editor, Mode};
use super::Input;
use crate::app::{App, NodeId};
use anyhow::Result;
use kurbo::Rect;
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::Ime;
use winit::window::{
    ImeCapabilities, ImeEnableRequest, ImeHint, ImePurpose, ImeRequest, ImeRequestData,
    ImeSurroundingText, Window,
};

#[derive(Default)]
pub(super) struct ImeState {
    pub(super) field: Option<NodeId>,
    mode: Option<Mode>,
    area: Option<Rect>,
    context: Option<(u64, usize, usize)>,
    ready: bool,
}

impl Input {
    pub(super) fn sync_ime(&mut self, app: &mut App, window: &dyn Window) {
        let field = app.focused.filter(|_| self.active).and_then(|id| {
            let node = app.scene.node(id)?;
            node.input.as_ref()?;
            let editor = self.editors.get(&id)?;
            Some((id, Mode::from(node.attrs.mode.as_str()), editor))
        });
        self.ime.sync(app, window, field);
    }

    pub(super) fn ime_event(&mut self, app: &mut App, event: Ime) -> Result<bool> {
        match event {
            Ime::Enabled => {
                self.ime.ready = self.ime.field.is_some();
                return Ok(false);
            }
            Ime::Disabled => {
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
            Ime::Preedit(text, cursor) => {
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
            Ime::Commit(text) => {
                app.painter.clear_preedit();
                if !app.dispatch(id, "ime_commit", &text)? {
                    self.edit(app, id, |editor, mode| {
                        editor.insert(&text, mode, Edit::Separate)
                    })?;
                }
            }
            Ime::DeleteSurrounding {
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

pub(super) fn cursor_area(app: &App, id: NodeId) -> Option<Rect> {
    app.painter
        .caret_rect(id)
        .or_else(|| app.painter.visible_rect(id))
}

impl ImeState {
    pub(super) fn reset(&mut self, app: &mut App, window: &dyn Window) {
        app.painter.clear_preedit();
        if self.field.take().is_some() {
            let _ = window.request_ime_update(ImeRequest::Disable);
        }
        self.mode = None;
        self.area = None;
        self.context = None;
        self.ready = false;
    }

    fn sync(&mut self, app: &mut App, window: &dyn Window, field: Option<(NodeId, Mode, &Editor)>) {
        let Some((id, mode, editor)) = field else {
            if self.field.is_some() {
                self.reset(app, window);
            }
            return;
        };
        let area = cursor_area(app, id);
        let (anchor, caret) = editor.selection();
        let context = (mode != Mode::Password).then(|| (editor.revision(), anchor, caret));
        if self.field != Some(id) || self.mode != Some(mode) {
            self.reset(app, window);
            let (hint, purpose) = match mode {
                Mode::Text => (ImeHint::NONE, ImePurpose::Normal),
                Mode::Multiline => (ImeHint::MULTILINE, ImePurpose::Normal),
                Mode::Password => (
                    ImeHint::HIDDEN_TEXT | ImeHint::SENSITIVE_DATA,
                    ImePurpose::Password,
                ),
                Mode::Number => (ImeHint::NONE, ImePurpose::Number),
            };
            let mut capabilities = ImeCapabilities::new()
                .with_cursor_area()
                .with_hint_and_purpose();
            let mut request =
                ime_area(area.unwrap_or(Rect::ZERO)).with_hint_and_purpose(hint, purpose);
            if context.is_some() {
                capabilities = capabilities.with_surrounding_text();
                request = request.with_surrounding_text(ime_context(editor.text(), anchor, caret));
            }
            let request =
                ImeEnableRequest::new(capabilities, request).expect("complete IME request");
            // On backends without IME, keyboard text and dead keys still work.
            let _ = window.request_ime_update(ImeRequest::Enable(request));
        } else {
            let area_changed = self.area != area;
            let context_changed = self.context != context;
            if area_changed || context_changed {
                let mut request = if area_changed {
                    ime_area(area.unwrap_or(Rect::ZERO))
                } else {
                    ImeRequestData::default()
                };
                if context_changed && context.is_some() {
                    request =
                        request.with_surrounding_text(ime_context(editor.text(), anchor, caret));
                }
                let _ = window.request_ime_update(ImeRequest::Update(request));
            }
        }
        self.field = Some(id);
        self.mode = Some(mode);
        self.area = area;
        self.context = context;
    }
}

pub(super) fn ime_context(text: &str, anchor: usize, caret: usize) -> ImeSurroundingText {
    // winit's constructor rejects the exact limit as well.
    let limit = ImeSurroundingText::MAX_TEXT_BYTES - 1;
    let selection = caret.abs_diff(anchor);
    if selection > limit {
        return ImeSurroundingText::new(String::new(), 0, 0).expect("empty IME context");
    }
    let start = text.ceil_char_boundary(anchor.min(caret).saturating_sub((limit - selection) / 2));
    let end = text.floor_char_boundary(start.saturating_add(limit));
    ImeSurroundingText::new(text[start..end].to_owned(), caret - start, anchor - start)
        .expect("bounded IME context on UTF-8 boundaries")
}

fn ime_area(rect: Rect) -> ImeRequestData {
    ImeRequestData::default().with_cursor_area(
        PhysicalPosition::new(rect.x0.round() as i32, rect.y0.round() as i32).into(),
        PhysicalSize::new(
            rect.width().ceil().max(1.0) as u32,
            rect.height().ceil().max(1.0) as u32,
        )
        .into(),
    )
}
