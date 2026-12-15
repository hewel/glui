use anyhow::{Context, Result, bail, ensure};
use glui_vm::Value;
use winit::cursor::CursorIcon;

use super::{App, NodeId, Scene, budget::Budget};

pub(super) struct Handler {
    pub name: String,
    pub capture: bool,
    pub callback: Value,
}

// The runtime always installs new callbacks. Only changes to the hit targets or
// presentation need to invalidate a retained node's paint cache.
impl PartialEq for Handler {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name && self.capture == other.capture
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Side {
    Top,
    Right,
    Bottom,
    Left,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Align {
    Start,
    Center,
    End,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Placement {
    pub side: Side,
    pub align: Align,
    pub gap: u16,
    pub padding: u16,
    pub flip: bool,
    pub shift: bool,
}

#[derive(PartialEq)]
pub(super) enum Anchor {
    Parent,
    Id(String),
}

impl Anchor {
    pub(super) fn bytes(&self) -> usize {
        match self {
            Self::Parent => 0,
            Self::Id(id) => id.capacity(),
        }
    }

    fn parse(value: &str, previous: usize, budget: &mut Budget) -> Result<(Self, Placement)> {
        ensure!(value.len() <= 320, "anchor metadata limit exceeded");
        // Keep the target last: IDs may themselves contain commas.
        let mut fields = value.splitn(7, ',');
        let mut next = || fields.next().context("incomplete anchor");
        let side = match next()? {
            "top" => Side::Top,
            "right" => Side::Right,
            "bottom" => Side::Bottom,
            "left" => Side::Left,
            _ => bail!("invalid anchor side"),
        };
        let align = match next()? {
            "start" => Align::Start,
            "center" => Align::Center,
            "end" => Align::End,
            _ => bail!("invalid anchor alignment"),
        };
        let length = |s: &str| -> Result<u16> {
            ensure!(
                s.bytes().all(|b| b.is_ascii_digit()),
                "invalid anchor length"
            );
            let px = s.parse::<u16>().context("invalid anchor length")?;
            ensure!(px <= 16384, "anchor length limit exceeded");
            Ok(px)
        };
        let placement = Placement {
            side,
            align,
            gap: length(next()?)?,
            padding: length(next()?)?,
            flip: next()?.parse().context("invalid anchor flip")?,
            shift: next()?.parse().context("invalid anchor shift")?,
        };
        let target = match next()? {
            "parent" => {
                budget.replace_bytes(previous, 0)?;
                Self::Parent
            }
            target => {
                let id = target
                    .strip_prefix("id:")
                    .context("invalid anchor target")?;
                ensure!((1..=256).contains(&id.len()), "invalid anchor ID length");
                budget.replace_bytes(previous, id.len())?;
                Self::Id(id.to_owned())
            }
        };
        Ok((target, placement))
    }
}

pub(super) use accesskit::Live as LiveMode;

pub(super) fn live_mode(value: &str) -> Result<LiveMode> {
    match value {
        "off" => Ok(LiveMode::Off),
        "polite" => Ok(LiveMode::Polite),
        "assertive" => Ok(LiveMode::Assertive),
        _ => bail!("invalid a11y_live: expected off, polite, or assertive"),
    }
}

#[derive(PartialEq)]
pub(super) struct Attributes {
    pub id: String,
    pub anchor: Option<(Anchor, Placement)>,
    pub anchor_backdrop: bool,
    pub role: String,
    pub cursor: Option<CursorIcon>,
    pub label: String,
    pub mode: String,
    pub selectable: bool,
    pub spans: String,
    pub scope: String,
    pub image: String,
    pub canvas: String,
    pub font: String,
    pub direction: String,
    pub locale: String,
    pub contrast: String,
    pub description: String,
    pub a11y_hidden: bool,
    pub a11y_private: bool,
    pub decorations: bool,
    pub transparent: bool,
    pub window_persist: bool,
    pub drag_region: bool,
    pub drag_source: bool,
    pub drag_ghost: bool,
    pub gesture_scope: bool,
    pub a11y_level: Option<usize>,
    pub a11y_expanded: Option<bool>,
    pub a11y_live: Option<LiveMode>,
    pub a11y_atomic: Option<bool>,
    pub a11y_value: Option<f64>,
    pub a11y_min: Option<f64>,
    pub a11y_max: Option<f64>,
    pub tab_index: i32,
    pub disabled: bool,
    pub selected: bool,
    pub checked: bool,
    pub invalid: bool,
    pub modal: bool,
    pub prevent_close: bool,
    pub focus: bool,
    pub handlers: Vec<Handler>,
}

impl Default for Attributes {
    fn default() -> Self {
        Self {
            id: String::new(),
            anchor: None,
            anchor_backdrop: false,
            role: String::new(),
            cursor: None,
            label: String::new(),
            mode: String::new(),
            selectable: false,
            spans: String::new(),
            scope: String::new(),
            image: String::new(),
            canvas: String::new(),
            font: String::new(),
            direction: String::new(),
            locale: String::new(),
            contrast: String::new(),
            description: String::new(),
            a11y_hidden: false,
            a11y_private: false,
            decorations: true,
            transparent: false,
            window_persist: false,
            drag_region: false,
            drag_source: false,
            drag_ghost: true,
            gesture_scope: false,
            a11y_level: None,
            a11y_expanded: None,
            a11y_live: None,
            a11y_atomic: None,
            a11y_value: None,
            a11y_min: None,
            a11y_max: None,
            tab_index: i32::MIN,
            disabled: false,
            selected: false,
            checked: false,
            invalid: false,
            modal: false,
            prevent_close: false,
            focus: false,
            handlers: Vec::new(),
        }
    }
}

impl Attributes {
    pub(super) fn content_changed(&self, other: &Self) -> bool {
        self.spans != other.spans
            || self.image != other.image
            || self.canvas != other.canvas
            || self.font != other.font
            || self.direction != other.direction
            || self.locale != other.locale
            || self.contrast != other.contrast
            || self.mode != other.mode
            || self.a11y_private != other.a11y_private
    }

    pub(super) fn set(&mut self, key: &str, value: &str, budget: &mut Budget) -> Result<()> {
        budget.charge_attribute_work(value.len())?;
        let mut replace = |target: &mut String, prefix: &str| -> Result<()> {
            let bytes = prefix.len() + value.len();
            budget.replace_bytes(target.capacity(), bytes)?;
            if key == "canvas" {
                super::canvas::validate(value)?;
            }
            if target.capacity() == bytes {
                target.clear();
            } else {
                *target = String::with_capacity(bytes);
            }
            target.push_str(prefix);
            target.push_str(value);
            Ok(())
        };
        match key {
            "id" => replace(&mut self.id, "")?,
            "anchor" => {
                let previous = self.anchor.as_ref().map_or(0, |(target, _)| target.bytes());
                self.anchor = Some(Anchor::parse(value, previous, budget)?);
            }
            "anchor_backdrop" => self.anchor_backdrop = value.parse()?,
            "role" => replace(&mut self.role, "")?,
            "cursor" => self.cursor = Some(value.parse().context("invalid cursor")?),
            "label" => replace(&mut self.label, "")?,
            "mode" => replace(&mut self.mode, "")?,
            "selectable" => self.selectable = value.parse()?,
            "spans" => {
                ensure!(value.len() <= 32 * 1024, "span metadata limit exceeded");
                replace(&mut self.spans, "")?;
            }
            "scope" => replace(&mut self.scope, "")?,
            "image" => replace(&mut self.image, "")?,
            "canvas" => replace(&mut self.canvas, "")?,
            "font" => replace(&mut self.font, "")?,
            "direction" if matches!(value, "" | "auto" | "rtl" | "ltr") => {
                replace(&mut self.direction, "")?
            }
            "locale" => replace(&mut self.locale, "")?,
            "contrast" if matches!(value, "" | "normal" | "high") => {
                replace(&mut self.contrast, "")?
            }
            "description" => replace(&mut self.description, "")?,
            "a11y_hidden" => self.a11y_hidden = value.parse()?,
            "a11y_private" => self.a11y_private = value.parse()?,
            "decorations" => self.decorations = value.parse()?,
            "transparent" => self.transparent = value.parse()?,
            "window_persist" => self.window_persist = value.parse()?,
            "drag_region" => self.drag_region = value.parse()?,
            "drag_source" => self.drag_source = value.parse()?,
            "drag_ghost" if matches!(value, "auto" | "none") => self.drag_ghost = value == "auto",
            "gesture_scope" => self.gesture_scope = value.parse()?,
            "a11y_level" => self.a11y_level = Some(value.parse()?),
            "a11y_expanded" => self.a11y_expanded = Some(value.parse()?),
            "a11y_live" => self.a11y_live = Some(live_mode(value)?),
            "a11y_atomic" => self.a11y_atomic = Some(value.parse()?),
            "a11y_value" | "a11y_min" | "a11y_max" => {
                let number = value.parse::<f64>()?;
                ensure!(number.is_finite(), "expected finite accessibility value");
                match key {
                    "a11y_value" => self.a11y_value = Some(number),
                    "a11y_min" => self.a11y_min = Some(number),
                    _ => self.a11y_max = Some(number),
                }
            }
            "icon" => replace(&mut self.image, "icon:")?,
            "tab_index" => self.tab_index = value.parse().context("invalid tab index")?,
            "disabled" => self.disabled = value.parse()?,
            "selected" => self.selected = value.parse()?,
            "checked" => self.checked = value.parse()?,
            "invalid" => self.invalid = value.parse()?,
            "modal" => self.modal = value.parse()?,
            "prevent_close" => self.prevent_close = value.parse()?,
            "focus" => self.focus = value.parse()?,
            _ => bail!("unknown UI attribute {key:?}"),
        }
        Ok(())
    }

    pub(super) fn validate_callback(callback: &Value) -> Result<()> {
        ensure!(
            matches!(callback, Value::Closure(_)),
            "expected event callback"
        );
        Ok(())
    }

    pub(super) fn listen(
        &mut self,
        name: Result<&str>,
        capture: bool,
        callback: &Value,
        budget: &mut Budget,
    ) -> Result<()> {
        Self::validate_callback(callback)?;
        let name = name?;
        let capacity = self.handlers.capacity();
        let extra = if self.handlers.len() == capacity {
            capacity.max(1)
        } else {
            0
        };
        budget.charge_bytes(name.len() + extra * size_of::<Handler>())?;
        self.handlers.reserve_exact(extra);
        self.handlers.push(Handler {
            name: name.to_owned(),
            capture,
            callback: callback.clone(),
        });
        Ok(())
    }
}

impl Scene {
    pub(super) fn prevent_close(&self) -> bool {
        self.nodes.iter().any(|node| node.attrs.prevent_close)
    }

    fn ancestry(&self, id: NodeId) -> impl Iterator<Item = usize> + '_ {
        std::iter::successors(self.index.get(&id).copied(), |&i| self.nodes[i].parent)
    }

    pub(super) fn blocked(&self, id: NodeId) -> bool {
        let mut inside = self.modal.is_none();
        let mut found = false;
        for index in self.ancestry(id) {
            found = true;
            if self.nodes[index].attrs.disabled {
                return true;
            }
            inside |= self.modal == Some(index);
        }
        !found || !inside
    }
}

impl App {
    pub(super) fn dispatch(&mut self, id: NodeId, name: &str, data: &str) -> Result<bool> {
        if self.tools.paused() {
            return Ok(true);
        }
        let cleanup = matches!(
            name,
            "blur" | "pointer_leave" | "pointer_cancel" | "drag_cancel" | "drop_leave"
        );
        if self.scene.blocked(id) && (!cleanup || self.scene.node(id).is_none()) {
            return Ok(true);
        }
        // Snapshot only matching listeners before any handler can reorder the tree.
        let mut capture = Vec::new();
        let mut bubble = Vec::new();
        for i in self.scene.ancestry(id) {
            let handlers = &self.scene.nodes[i].attrs.handlers;
            for handler in handlers
                .iter()
                .rev()
                .filter(|h| h.capture && h.name == name)
            {
                capture.push(handler.callback.clone());
            }
            for handler in handlers.iter().filter(|h| !h.capture && h.name == name) {
                bubble.push(handler.callback.clone());
            }
            if Some(i) == self.scene.modal
                || (self.scene.nodes[i].attrs.gesture_scope
                    && matches!(name, "drag_start" | "drag" | "drag_end" | "drag_cancel"))
            {
                break;
            }
        }
        if capture.is_empty() && bubble.is_empty() {
            return Ok(false);
        }
        self.vm.begin();
        let payload = Value::string(data);
        for callback in capture.iter().rev().chain(&bubble) {
            let result = self.vm.apply(callback, &[&payload])?;
            let Value::Bool(stop) = result.field(1)? else {
                bail!("event handler returned an invalid stop flag")
            };
            self.update(result.field(0)?.clone())?;
            if *stop {
                return Ok(true);
            }
        }
        Ok(self.scene.blocked(id))
    }
}
