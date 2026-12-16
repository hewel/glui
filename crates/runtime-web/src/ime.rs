use glui_runtime_core::{CompositionEvent, MountToken, TextInputState};

type Client = (u64, Option<MountToken>);

// Clamp incomplete surrogate pairs and partial UTF-8 characters to their start.
fn utf16_to_utf8_byte(s: &str, mut col: usize) -> usize {
    for (byte, ch) in s.char_indices() {
        if col < ch.len_utf16() {
            return byte;
        }
        col -= ch.len_utf16();
    }
    s.len()
}

fn utf8_byte_to_utf16(s: &str, byte: usize) -> usize {
    s[..s.floor_char_boundary(byte)].encode_utf16().count()
}

#[derive(Default, PartialEq, Eq)]
pub(crate) enum Phase {
    #[default]
    Idle,
    Composing,
    Committed,
}

impl Phase {
    // A full enable can subsume a disable in the host's pending actions.
    // Return whether the old DOM session must lose focus before installing the new one.
    fn bind(&mut self, current: &mut Option<Client>, next: &TextInputState) -> bool {
        if *current == Some(next.client) && next.enable.is_none() {
            return false;
        }
        *self = Self::Idle;
        current.replace(next.client).is_some()
    }

    pub fn suppress_key(&self, key: &str, composing: bool, key_code: u32) -> bool {
        *self == Self::Composing || composing || key == "Process" || key_code == 229
    }

    pub fn composition(&mut self, name: &str, text: String) -> Option<CompositionEvent> {
        match name {
            "compositionstart" => {
                *self = Self::Composing;
                None
            }
            "compositionupdate" if *self == Self::Composing => {
                let end = text.len();
                Some(CompositionEvent::Preedit(text, Some((end, end))))
            }
            "compositionend" if *self == Self::Composing => {
                if text.is_empty() {
                    *self = Self::Idle;
                    Some(CompositionEvent::Preedit(text, None))
                } else {
                    *self = Self::Committed;
                    Some(CompositionEvent::Commit(text))
                }
            }
            // A delayed end after a focus transfer can still have an untagged input.
            "compositionend" if !text.is_empty() => {
                *self = Self::Committed;
                None
            }
            _ => None,
        }
    }

    pub fn suppress_beforeinput(&self, kind: &str) -> bool {
        *self == Self::Committed
            || matches!(kind, "insertFromComposition" | "insertCompositionText")
    }

    pub fn expire(&mut self) {
        if *self == Self::Committed {
            *self = Self::Idle;
        }
    }

    // Some browsers emit the final input before compositionend, others after it.
    // Only compositionend owns that edit, even if the next session types the same text.
    pub fn input(&mut self, kind: &str, composing: bool, text: String) -> Option<CompositionEvent> {
        if *self == Self::Composing || composing {
            return None;
        }
        let pending = *self == Self::Committed;
        self.expire();
        if pending
            || matches!(
                kind,
                "insertCompositionText" | "insertFromComposition" | "insertFromPaste"
            )
            || text.is_empty()
        {
            return None;
        }
        Some(CompositionEvent::Commit(text))
    }
}

#[cfg(target_arch = "wasm32")]
pub(crate) use dom::Proxy;

#[cfg(target_arch = "wasm32")]
mod dom {
    use super::*;
    use glui_runtime_core::{Mode, SurroundingText};
    use wasm_bindgen::prelude::*;
    use web_sys::{Document, FocusOptions, HtmlCanvasElement, HtmlElement, HtmlTextAreaElement};

    pub(crate) struct Proxy {
        pub node: HtmlTextAreaElement,
        pub phase: Phase,
        client: Option<Client>,
        context: Option<SurroundingText>,
    }

    impl Proxy {
        pub fn new(document: &Document, canvas: &HtmlCanvasElement) -> Result<Self, JsValue> {
            let node: HtmlTextAreaElement = document.create_element("textarea")?.dyn_into()?;
            node.set_class_name("glui-ime-proxy");
            node.set_tab_index(-1);
            for (key, value) in [
                ("autocomplete", "off"),
                ("autocorrect", "off"),
                ("autocapitalize", "off"),
                ("spellcheck", "false"),
                ("aria-hidden", "true"),
                ("wrap", "off"),
            ] {
                node.set_attribute(key, value)?;
            }
            node.style().set_css_text("position:absolute;opacity:0;pointer-events:none;resize:none;border:0;padding:0;margin:0;overflow:hidden;left:0;top:0;width:1px;height:1px;font-size:16px");
            canvas
                .parent_element()
                .or_else(|| document.body().map(Into::into))
                .ok_or_else(|| JsError::new("missing textarea container"))?
                .append_child(&node)?;
            Ok(Self {
                node,
                phase: Phase::Idle,
                client: None,
                context: None,
            })
        }

        pub fn enabled(&self) -> bool {
            self.client.is_some()
        }

        pub fn disable(&mut self) {
            self.client = None;
            self.phase = Phase::Idle;
            self.context = None;
            self.node.set_value("");
        }

        pub fn sync(
            &mut self,
            canvas: &HtmlCanvasElement,
            document: &Document,
            scale: f64,
            state: TextInputState,
        ) -> Result<(), JsValue> {
            if self.phase.bind(&mut self.client, &state) {
                // Hop through the canvas so internal focus listeners see a related target.
                transfer(document, &self.node, canvas)?;
                self.context = None;
                self.node.set_value("");
            }
            if let Some(mode) = state.enable {
                self.node.set_attribute(
                    "inputmode",
                    if mode == Mode::Number {
                        "decimal"
                    } else {
                        "text"
                    },
                )?;
                self.node.style().set_property(
                    "-webkit-text-security",
                    if mode == Mode::Password {
                        "disc"
                    } else {
                        "none"
                    },
                )?;
            }
            if let Some(area) = state.area {
                // Siblings share the same offset parent even in a static container.
                let style = self.node.style();
                for (name, px) in [
                    (
                        "left",
                        f64::from(canvas.offset_left() + canvas.client_left()) + area.x0 / scale,
                    ),
                    (
                        "top",
                        f64::from(canvas.offset_top() + canvas.client_top()) + area.y0 / scale,
                    ),
                    ("width", (area.width() / scale).max(1.)),
                    ("height", (area.height() / scale).max(1.)),
                ] {
                    style.set_property(name, &format!("{px}px"))?;
                }
            }
            // Area-only deltas omit surrounding; an enable always resets it first.
            if state.surrounding.is_some() {
                self.context = state.surrounding;
                self.restore()?;
            }
            Ok(())
        }

        pub fn private(&self) -> bool {
            self.context.is_none()
        }

        pub fn restore(&self) -> Result<(), JsValue> {
            if self.phase == Phase::Composing {
                return Ok(());
            }
            let Some(s) = &self.context else {
                self.node.set_value("");
                return Ok(());
            };
            self.node.set_value(&s.text);
            let anchor = utf8_byte_to_utf16(&s.text, s.anchor) as u32;
            let caret = utf8_byte_to_utf16(&s.text, s.caret) as u32;
            self.node.set_selection_range_with_direction(
                anchor.min(caret),
                anchor.max(caret),
                if anchor > caret {
                    "backward"
                } else {
                    "forward"
                },
            )
        }

        // InputEvent.data can be null for replacement text and dictation.
        pub fn inserted(&self) -> Result<String, JsValue> {
            let value = self.node.value();
            let end = utf16_to_utf8_byte(
                &value,
                self.node.selection_end()?.unwrap_or_default() as usize,
            );
            let start = self.context.as_ref().map_or(0, |s| s.anchor.min(s.caret));
            Ok(value.get(start..end).unwrap_or_default().to_owned())
        }

        pub fn transfer(
            &self,
            canvas: &HtmlCanvasElement,
            document: &Document,
        ) -> Result<(), JsValue> {
            if self.enabled() {
                transfer(document, canvas, &self.node)
            } else {
                transfer(document, &self.node, canvas)
            }
        }
    }

    fn transfer(document: &Document, from: &HtmlElement, to: &HtmlElement) -> Result<(), JsValue> {
        if document.active_element().as_ref() == Some(from.as_ref()) {
            let options = FocusOptions::new();
            options.set_prevent_scroll(true);
            to.focus_with_options(&options)?;
        }
        Ok(())
    }

    impl Drop for Proxy {
        fn drop(&mut self) {
            self.node.remove();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn direct_client_switch_aborts_composition_but_area_updates_do_not() {
        let mut phase = Phase::Idle;
        let mut client = Some((1, None));
        let mut state = TextInputState {
            client: (1, None),
            enable: None,
            area: Some(Default::default()),
            surrounding: None,
        };
        phase.composition("compositionstart", String::new());
        assert!(!phase.bind(&mut client, &state));
        assert!(matches!(
            phase.composition("compositionupdate", "old".into()),
            Some(CompositionEvent::Preedit(..))
        ));
        state.client = (2, None);
        state.enable = Some(glui_runtime_core::Mode::Text);
        assert!(phase.bind(&mut client, &state));
        assert!(phase.composition("compositionend", "old".into()).is_none());
        assert!(phase.input("insertText", false, "old".into()).is_none());
        phase.composition("compositionstart", String::new());
        assert!(
            matches!(phase.composition("compositionend", "new".into()), Some(CompositionEvent::Commit(s)) if s == "new")
        );
    }

    #[test]
    fn offsets_are_scalar_boundaries() {
        let text = "a中文😀b";
        for (col, byte) in [(0, 0), (1, 1), (2, 4), (3, 7), (5, 11), (6, 12)] {
            assert_eq!(utf16_to_utf8_byte(text, col), byte);
            assert_eq!(utf8_byte_to_utf16(text, byte), col);
        }
        assert_eq!(utf16_to_utf8_byte(text, 4), 7);
        assert_eq!(utf8_byte_to_utf16(text, 10), 3);
        assert_eq!(utf16_to_utf8_byte(text, 99), 12);
        assert_eq!(utf8_byte_to_utf16(text, 99), 6);
    }

    #[test]
    fn composition_owns_candidate_keys_and_commits_once_per_session() {
        let mut phase = Phase::Idle;
        for trailing in ["insertText", "insertFromComposition"] {
            phase.composition("compositionstart", String::new());
            for key in ["Enter", "Escape", "Backspace"] {
                assert!(phase.suppress_key(key, false, 0));
            }
            assert!(matches!(
                phase.composition("compositionupdate", "zhong".into()),
                Some(CompositionEvent::Preedit(..))
            ));
            assert!(
                phase
                    .input("insertCompositionText", true, "中".into())
                    .is_none()
            );
            assert!(
                matches!(phase.composition("compositionend", "中文".into()), Some(CompositionEvent::Commit(t)) if t == "中文")
            );
            assert!(phase.suppress_beforeinput(trailing));
            assert!(
                phase
                    .input(trailing, false, "different payload".into())
                    .is_none()
            );
        }
        assert!(!phase.suppress_key("Enter", false, 0));
        assert!(phase.suppress_key("Escape", true, 0));
        assert!(phase.suppress_key("Process", false, 0));
        assert!(phase.suppress_key("a", false, 229));
        phase.composition("compositionstart", String::new());
        assert!(matches!(
            phase.composition("compositionend", String::new()),
            Some(CompositionEvent::Preedit(_, None))
        ));
        assert!(matches!(
            phase.input("insertText", false, "中文".into()),
            Some(CompositionEvent::Commit(_))
        ));
    }
}
