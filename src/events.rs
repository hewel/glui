use anyhow::{Result, anyhow};
use blitz_traits::events::{BlitzKeyEvent, BlitzPointerEvent, BlitzScrollEvent, PointerKind};
use ibex_seam::{ContractShape, RegisteredRecordShape, push_record_with, register_record_shape};
use ibex_value::Value;
use ibex_vm::Vm;

use crate::Target;

/// Notifications for a mounted UI. `Click` is a programmatic activation without
/// pointer coordinates. Pointer hits carry the original Blitz pointer data.
pub enum Event {
    Click,
    PointerClick(BlitzPointerEvent),
    KeyDown(BlitzKeyEvent),
    KeyUp(BlitzKeyEvent),
    PointerDown(BlitzPointerEvent),
    PointerMove(BlitzPointerEvent),
    PointerUp(BlitzPointerEvent),
    PointerCancel(BlitzPointerEvent),
    GotPointerCapture(BlitzPointerEvent),
    LostPointerCapture(BlitzPointerEvent),
    Focus(Option<Target>),
    Blur(Option<Target>),
    FocusIn(Option<Target>),
    FocusOut(Option<Target>),
    Change { checked: bool, value: String },
    Input(String),
    Scroll(BlitzScrollEvent),
}

// The event index is the subscription bit in host/events.ts. Mount and
// dispose are requests, not events, and cannot be subscribed to.
pub(crate) const KINDS: [&str; 18] = [
    "click",
    "keydown",
    "keyup",
    "pointerdown",
    "pointermove",
    "pointerup",
    "pointercancel",
    "gotpointercapture",
    "lostpointercapture",
    "focus",
    "blur",
    "focusin",
    "focusout",
    "change",
    "input",
    "scroll",
    "mount",
    "dispose",
];

pub(crate) const MOUNT: usize = 16;
pub(crate) const DISPOSE: usize = 17;
pub(crate) const LISTEN_MASK: u32 = 0x003f_1ffe;

pub(crate) enum Field<'a> {
    Number(f64),
    Bool(bool),
    Text(&'a str),
}

pub(crate) enum Payload<'a> {
    Empty,
    Text(&'a str),
    Related(Option<Target>),
    Record(usize, &'a [(&'static str, Field<'a>)]),
}

impl Event {
    pub(crate) fn kind(&self) -> usize {
        match self {
            Self::Click | Self::PointerClick(_) => 0,
            Self::KeyDown(_) => 1,
            Self::KeyUp(_) => 2,
            Self::PointerDown(_) => 3,
            Self::PointerMove(_) => 4,
            Self::PointerUp(_) => 5,
            Self::PointerCancel(_) => 6,
            Self::GotPointerCapture(_) => 7,
            Self::LostPointerCapture(_) => 8,
            Self::Focus(_) => 9,
            Self::Blur(_) => 10,
            Self::FocusIn(_) => 11,
            Self::FocusOut(_) => 12,
            Self::Change { .. } => 13,
            Self::Input(_) => 14,
            Self::Scroll(_) => 15,
        }
    }

    // Keep field names and conversions identical in Direct, Frame and the
    // optional JSON comparison transport. No JSON allocation in native turns.
    pub(crate) fn with_payload<T>(&self, write: impl FnOnce(Payload<'_>) -> T) -> T {
        use Field::{Bool, Number, Text};
        match self {
            Self::Click => write(Payload::Empty),
            Self::Input(text) => write(Payload::Text(text)),
            Self::Focus(other)
            | Self::Blur(other)
            | Self::FocusIn(other)
            | Self::FocusOut(other) => write(Payload::Related(*other)),
            Self::Change { checked, value } => write(Payload::Record(
                0,
                &[("checked", Bool(*checked)), ("value", Text(value))],
            )),
            Self::Scroll(s) => write(Payload::Record(
                1,
                &[
                    ("top", Number(s.scroll_top)),
                    ("left", Number(s.scroll_left)),
                    ("scrollWidth", Number(s.scroll_width.into())),
                    ("scrollHeight", Number(s.scroll_height.into())),
                    ("clientWidth", Number(s.client_width.into())),
                    ("clientHeight", Number(s.client_height.into())),
                ],
            )),
            Self::KeyDown(k) | Self::KeyUp(k) => write(Payload::Record(
                2,
                &[
                    ("key", Text(&k.key.to_string())),
                    ("code", Text(&k.code.to_string())),
                    ("repeat", Bool(k.is_auto_repeating)),
                    ("isComposing", Bool(k.is_composing)),
                    ("altKey", Bool(k.modifiers.alt())),
                    ("ctrlKey", Bool(k.modifiers.ctrl())),
                    ("shiftKey", Bool(k.modifiers.shift())),
                    ("metaKey", Bool(k.modifiers.meta())),
                ],
            )),
            Self::PointerClick(p)
            | Self::PointerDown(p)
            | Self::PointerMove(p)
            | Self::PointerUp(p)
            | Self::PointerCancel(p)
            | Self::GotPointerCapture(p)
            | Self::LostPointerCapture(p) => {
                let kind = match p.id.kind() {
                    PointerKind::Mouse => "mouse",
                    PointerKind::Pen => "pen",
                    PointerKind::Finger => "touch",
                };
                write(Payload::Record(
                    3,
                    &[
                        ("clientX", Number(p.client_x().into())),
                        ("clientY", Number(p.client_y().into())),
                        ("pageX", Number(p.page_x().into())),
                        ("pageY", Number(p.page_y().into())),
                        ("offsetX", Number(p.element_x().into())),
                        ("offsetY", Number(p.element_y().into())),
                        ("button", Number((p.button as u8).into())),
                        ("buttons", Number(p.buttons.bits().into())),
                        ("pointerId", Number(p.id.as_i32().into())),
                        ("pointerType", Text(kind)),
                        ("isPrimary", Bool(p.is_primary)),
                        ("altKey", Bool(p.mods.alt())),
                        ("ctrlKey", Bool(p.mods.ctrl())),
                        ("shiftKey", Bool(p.mods.shift())),
                        ("metaKey", Bool(p.mods.meta())),
                    ],
                ))
            }
        }
    }
}

#[derive(Default)]
pub(crate) struct EventShapes([Option<RegisteredRecordShape>; 4]);

impl EventShapes {
    pub(crate) fn value(&mut self, vm: &mut Vm, event: &Event) -> Result<Value> {
        event.with_payload(|payload| match payload {
            Payload::Empty => Ok(Value::UNDEFINED),
            Payload::Related(other) => {
                Ok(other.map_or(Value::NULL, |t| Value::from_f64(t.id.into())))
            }
            Payload::Text(s) => vm
                .alloc_str(s)
                .map(Value::from_string)
                .map_err(|_| anyhow!("allocating input failed")),
            Payload::Record(index, fields) => {
                let shape = self.0[index].get_or_insert_with(|| {
                    let fields = fields
                        .iter()
                        .map(|(name, value)| {
                            let ty = match value {
                                Field::Number(_) => ContractShape::Number,
                                Field::Bool(_) => ContractShape::Bool,
                                Field::Text(_) => ContractShape::String,
                            };
                            (name.to_string(), ty)
                        })
                        .collect::<Vec<_>>();
                    register_record_shape(vm, &fields)
                });
                Ok(push_record_with(vm, shape, |row| {
                    for (slot, (_, value)) in fields.iter().enumerate() {
                        match value {
                            Field::Number(x) => row.set_f64(slot, *x)?,
                            Field::Bool(b) => row.set_bool(slot, *b),
                            Field::Text(s) => row.set_str_copied(slot, s)?,
                        }
                    }
                    Ok(())
                })?)
            }
        })
    }
}

#[cfg(any(test, feature = "gui-bench"))]
impl Payload<'_> {
    pub(crate) fn json(self) -> serde_json::Value {
        use serde_json::{Value, json};
        match self {
            Self::Empty => Value::Null,
            Self::Related(other) => json!(other.map(|t| t.id)),
            Self::Text(s) => json!(s),
            Self::Record(_, fields) => Value::Object(
                fields
                    .iter()
                    .map(|(key, field)| {
                        let value = match field {
                            Field::Number(n) => json!(n),
                            Field::Bool(b) => json!(b),
                            Field::Text(s) => json!(s),
                        };
                        (key.to_string(), value)
                    })
                    .collect(),
            ),
        }
    }
}
