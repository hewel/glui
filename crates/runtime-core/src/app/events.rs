use super::input::Cursor;
use anyhow::{Context, Result, bail, ensure};
use glui_vm::Value;

use super::{App, NodeId, Scene, budget::Budget};

pub struct Handler {
    pub name: String,
    pub capture: bool,
    pub callback: Value,
}

impl Handler {
    /// With no payload, discover listeners for any chord of this event.
    pub fn matches(&self, name: &str, data: Option<&str>) -> bool {
        self.name == name
            || matches!(name, "key_down" | "key_repeat" | "key_up")
                && self
                    .name
                    .strip_prefix(name)
                    .and_then(|suffix| suffix.strip_prefix(':'))
                    .is_some_and(|keys| {
                        keys.split('|')
                            .any(|key| !key.is_empty() && data.is_none_or(|chord| chord == key))
                    })
    }
}

// The runtime always installs new callbacks. Only changes to the hit targets or
// presentation need to invalidate a retained node's paint cache.
impl PartialEq for Handler {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name && self.capture == other.capture
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Side {
    Top,
    Right,
    Bottom,
    Left,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Align {
    Start,
    Center,
    End,
}

#[derive(Clone, Copy, PartialEq)]
pub struct Placement {
    pub side: Side,
    pub align: Align,
    pub gap: u16,
    pub padding: u16,
    pub flip: bool,
    pub shift: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AnchorWidth {
    #[default]
    Intrinsic,
    Match,
    AtLeast,
}

#[derive(Clone, PartialEq)]
pub enum Anchor {
    Parent,
    Id(String),
}

impl Anchor {
    pub fn bytes(&self) -> usize {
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LiveMode {
    Off,
    Polite,
    Assertive,
}

pub fn live_mode(value: &str) -> Result<LiveMode> {
    match value {
        "off" => Ok(LiveMode::Off),
        "polite" => Ok(LiveMode::Polite),
        "assertive" => Ok(LiveMode::Assertive),
        _ => bail!("invalid a11y_live: expected off, polite, or assertive"),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortMode {
    Ascending,
    Descending,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Popup {
    None,
    Menu,
    Listbox,
    Tree,
    Grid,
    Dialog,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Orientation {
    Horizontal,
    Vertical,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckState {
    Unchecked,
    Checked,
    Mixed,
}

fn check_state(value: &str) -> Result<CheckState> {
    match value {
        "false" => Ok(CheckState::Unchecked),
        "true" => Ok(CheckState::Checked),
        "mixed" => Ok(CheckState::Mixed),
        _ => bail!("expected true, false, or mixed"),
    }
}

fn positive(value: &str) -> Result<Option<usize>> {
    if value.is_empty() {
        return Ok(None);
    }
    ensure!(
        value.bytes().all(|b| b.is_ascii_digit()),
        "expected positive decimal"
    );
    Ok(Some(value.parse::<std::num::NonZeroUsize>()?.get()))
}

#[derive(Default)]
pub struct Attributes {
    pub id: String,
    pub handlers: Vec<Handler>,
    extra: Option<Box<NodeExtras>>,
    pub disabled: bool,
    pub selected: bool,
    pub checked: bool,
    pub invalid: bool,
    pub modal: bool,
    pub selectable: bool,
    pub focus: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LayerKind {
    NonModal,
    Modal,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum OutsidePointer {
    Pass,
    Block,
    Ignore,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FocusPolicy {
    None,
    Restore,
    TrapRestore,
}

#[derive(PartialEq)]
pub struct ExtraAttributes {
    pub layer: Option<LayerKind>,
    pub layer_parent: String,
    pub layer_trigger: String,
    pub outside_pointer: Option<OutsidePointer>,
    pub focus_policy: Option<FocusPolicy>,
    pub inert: bool,
    pub roving: bool,
    pub anchor: Option<(Anchor, Placement)>,
    pub anchor_backdrop: bool,
    pub anchor_width: AnchorWidth,
    pub anchor_max_available_height: bool,
    pub role: String,
    pub cursor: Option<Cursor>,
    pub label: String,
    pub mode: String,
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
    pub a11y_labelled_by: String,
    pub a11y_described_by: String,
    pub a11y_controls: String,
    pub a11y_active_descendant: String,
    pub a11y_has_popup: Option<Popup>,
    pub a11y_orientation: Option<Orientation>,
    pub a11y_pos_in_set: Option<usize>,
    pub a11y_set_size: Option<usize>,
    pub checked_mixed: bool,
    pub pressed: Option<CheckState>,
    pub a11y_level: Option<usize>,
    pub a11y_expanded: Option<bool>,
    pub a11y_live: Option<LiveMode>,
    pub a11y_atomic: Option<bool>,
    pub a11y_sort: Option<SortMode>,
    pub a11y_value: Option<f64>,
    pub a11y_min: Option<f64>,
    pub a11y_max: Option<f64>,
    pub tab_index: i32,
    pub prevent_close: bool,
}

// Keep UI-thread-only data out of the shared empty attributes and avoid
// increasing the size of every ordinary node.
pub(crate) struct NodeLifecycle {
    pub leaving: bool,
    pub generation: i64,
    pub force_reduced: bool,
    pub on_complete: Option<Value>,
}

// Like handlers, a replacement callback is published without restyling.
impl PartialEq for NodeLifecycle {
    fn eq(&self, other: &Self) -> bool {
        self.leaving == other.leaving
            && self.generation == other.generation
            && self.force_reduced == other.force_reduced
    }
}

#[derive(Default)]
struct NodeExtras {
    lifecycle: Option<NodeLifecycle>,
    attrs: ExtraAttributes,
    surface: Option<std::rc::Rc<super::surfaces::SurfaceDescriptor>>,
}

static DEFAULT_EXTRA: ExtraAttributes = ExtraAttributes::empty();

impl ExtraAttributes {
    const fn empty() -> Self {
        Self {
            layer: None,
            layer_parent: String::new(),
            layer_trigger: String::new(),
            outside_pointer: None,
            focus_policy: None,
            inert: false,
            roving: false,
            anchor: None,
            anchor_backdrop: false,
            anchor_width: AnchorWidth::Intrinsic,
            anchor_max_available_height: false,
            role: String::new(),
            cursor: None,
            label: String::new(),
            mode: String::new(),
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
            a11y_labelled_by: String::new(),
            a11y_described_by: String::new(),
            a11y_controls: String::new(),
            a11y_active_descendant: String::new(),
            a11y_has_popup: None,
            a11y_orientation: None,
            a11y_pos_in_set: None,
            a11y_set_size: None,
            checked_mixed: false,
            pressed: None,
            a11y_level: None,
            a11y_expanded: None,
            a11y_live: None,
            a11y_atomic: None,
            a11y_sort: None,
            a11y_value: None,
            a11y_min: None,
            a11y_max: None,
            tab_index: i32::MIN,
            prevent_close: false,
        }
    }
}

impl Default for ExtraAttributes {
    fn default() -> Self {
        Self::empty()
    }
}

impl std::ops::Deref for Attributes {
    type Target = ExtraAttributes;

    fn deref(&self) -> &Self::Target {
        self.extra().unwrap_or(&DEFAULT_EXTRA)
    }
}

impl PartialEq for Attributes {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
            && self.handlers == other.handlers
            && self.disabled == other.disabled
            && self.selected == other.selected
            && self.checked == other.checked
            && self.invalid == other.invalid
            && self.modal == other.modal
            && self.selectable == other.selectable
            && self.focus == other.focus
            && self.surface() == other.surface()
            && self.lifecycle() == other.lifecycle()
            && ((self.extra.is_none() && other.extra.is_none()) || **self == **other)
    }
}

// Accessibility numbers are validated as finite before storage.
impl Eq for Attributes {}

impl Attributes {
    pub(crate) fn lifecycle(&self) -> Option<&NodeLifecycle> {
        self.extra.as_ref()?.lifecycle.as_ref()
    }

    pub(super) fn set_lifecycle(&mut self, binding: NodeLifecycle) {
        self.extra.get_or_insert_with(Box::default).lifecycle = Some(binding);
    }

    pub fn extra(&self) -> Option<&ExtraAttributes> {
        self.extra.as_ref().map(|e| &e.attrs)
    }

    pub fn extra_mut(&mut self) -> &mut ExtraAttributes {
        &mut self.extra.get_or_insert_with(Box::default).attrs
    }

    pub(super) fn surface(&self) -> Option<&std::rc::Rc<super::surfaces::SurfaceDescriptor>> {
        self.extra.as_ref()?.surface.as_ref()
    }

    pub(super) fn set_surface(&mut self, surface: std::rc::Rc<super::surfaces::SurfaceDescriptor>) {
        self.extra.get_or_insert_with(Box::default).surface = Some(surface);
    }

    pub(super) fn layer_changed(&self, other: &Self) -> bool {
        self.modal != other.modal
            || self.inert != other.inert
            || self.layer != other.layer
            || self.layer_parent != other.layer_parent
            || self.layer_trigger != other.layer_trigger
            || self.focus_policy != other.focus_policy
            || self.outside_pointer != other.outside_pointer
    }

    pub fn content_changed(&self, other: &Self) -> bool {
        if self.extra.is_none() && other.extra.is_none() {
            return false;
        }
        self.image != other.image
            || self.surface() != other.surface()
            || self.canvas != other.canvas
            || self.font != other.font
            || self.direction != other.direction
            || self.locale != other.locale
            || self.mode != other.mode
            || self.a11y_private != other.a11y_private
    }

    pub fn set(&mut self, key: &str, value: &str, budget: &mut Budget) -> Result<()> {
        budget.charge_attribute_work(value.len())?;
        let replace = |target: &mut String, prefix: &str| {
            let bytes = prefix.len() + value.len();
            if target.capacity() == bytes {
                target.clear();
            } else {
                *target = String::with_capacity(bytes);
            }
            target.push_str(prefix);
            target.push_str(value);
        };
        // Check the budget and validate before materializing cold storage.
        macro_rules! text {
            ($field:ident) => {
                text!($field, "")
            };
            ($field:ident, $prefix:literal) => {{
                let bytes = $prefix.len() + value.len();
                budget.replace_bytes(self.$field.capacity(), bytes)?;
                if key == "canvas" {
                    super::canvas::validate(value)?;
                }
                if bytes != 0 || self.extra.is_some() {
                    replace(&mut self.extra_mut().$field, $prefix);
                }
            }};
        }
        macro_rules! set_extra {
            ($field:ident, $value:expr) => {{
                let parsed = $value;
                if self.extra.is_some() || parsed != DEFAULT_EXTRA.$field {
                    self.extra_mut().$field = parsed;
                }
            }};
        }
        match key {
            "id" => {
                budget.replace_bytes(self.id.capacity(), value.len())?;
                replace(&mut self.id, "");
            }
            "anchor" => {
                let previous = self.anchor.as_ref().map_or(0, |(target, _)| target.bytes());
                let anchor = Anchor::parse(value, previous, budget)?;
                self.extra_mut().anchor = Some(anchor);
            }
            "anchor_backdrop" => set_extra!(anchor_backdrop, value.parse()?),
            "anchor_width" => set_extra!(
                anchor_width,
                match value {
                    "intrinsic" => AnchorWidth::Intrinsic,
                    "match" => AnchorWidth::Match,
                    "at_least" => AnchorWidth::AtLeast,
                    _ => bail!("invalid anchor width"),
                }
            ),
            "anchor_max_available_height" => {
                set_extra!(anchor_max_available_height, value.parse()?)
            }
            "role" => text!(role),
            "cursor" => self.extra_mut().cursor = Some(value.parse().context("invalid cursor")?),
            "label" => text!(label),
            "mode" => text!(mode),
            "selectable" => self.selectable = value.parse()?,
            "spans" => {
                ensure!(value.len() <= 32 * 1024, "span metadata limit exceeded");
                text!(spans);
            }
            "scope" => text!(scope),
            "image" => text!(image),
            "canvas" => text!(canvas),
            "font" => text!(font),
            "direction" if matches!(value, "" | "auto" | "rtl" | "ltr") => text!(direction),
            "locale" => text!(locale),
            "contrast" if matches!(value, "" | "normal" | "high") => text!(contrast),
            "description" => text!(description),
            "a11y_hidden" => set_extra!(a11y_hidden, value.parse()?),
            "a11y_private" => set_extra!(a11y_private, value.parse()?),
            "decorations" => set_extra!(decorations, value.parse()?),
            "transparent" => set_extra!(transparent, value.parse()?),
            "window_persist" => set_extra!(window_persist, value.parse()?),
            "drag_region" => set_extra!(drag_region, value.parse()?),
            "drag_source" => set_extra!(drag_source, value.parse()?),
            "drag_ghost" if matches!(value, "auto" | "true" | "none") => {
                set_extra!(drag_ghost, value != "none")
            }
            "gesture_scope" => set_extra!(gesture_scope, value.parse()?),
            "a11y_labelled_by" | "a11y_described_by" | "a11y_controls" => {
                ensure!(
                    value.is_empty()
                        || value
                            .split(' ')
                            .all(|id| !id.is_empty() && !id.contains(char::is_whitespace)),
                    "expected space-separated IDs for {key}"
                );
                match key {
                    "a11y_labelled_by" => text!(a11y_labelled_by),
                    "a11y_described_by" => text!(a11y_described_by),
                    _ => text!(a11y_controls),
                }
            }
            "a11y_active_descendant" => {
                ensure!(!value.contains(char::is_whitespace), "expected a single ID");
                text!(a11y_active_descendant);
            }
            "a11y_has_popup" => set_extra!(
                a11y_has_popup,
                match value {
                    "" => None,
                    "none" => Some(Popup::None),
                    "menu" => Some(Popup::Menu),
                    "listbox" => Some(Popup::Listbox),
                    "tree" => Some(Popup::Tree),
                    "grid" => Some(Popup::Grid),
                    "dialog" => Some(Popup::Dialog),
                    _ => bail!("invalid a11y_has_popup"),
                }
            ),
            "a11y_orientation" => set_extra!(
                a11y_orientation,
                match value {
                    "" => None,
                    "horizontal" => Some(Orientation::Horizontal),
                    "vertical" => Some(Orientation::Vertical),
                    _ => bail!("invalid a11y_orientation"),
                }
            ),
            "a11y_pos_in_set" => set_extra!(a11y_pos_in_set, positive(value)?),
            "a11y_set_size" => set_extra!(a11y_set_size, positive(value)?),
            "a11y_level" => self.extra_mut().a11y_level = Some(value.parse()?),
            "a11y_expanded" => self.extra_mut().a11y_expanded = Some(value.parse()?),
            "a11y_live" => self.extra_mut().a11y_live = Some(live_mode(value)?),
            "a11y_atomic" => self.extra_mut().a11y_atomic = Some(value.parse()?),
            "a11y_sort" => set_extra!(
                a11y_sort,
                match value {
                    "ascending" => Some(SortMode::Ascending),
                    "descending" => Some(SortMode::Descending),
                    "other" => Some(SortMode::Other),
                    "none" | "" => None,
                    _ => bail!("invalid a11y_sort: expected ascending, descending, other, or none"),
                }
            ),
            "a11y_value" | "a11y_min" | "a11y_max" => {
                let number = value.parse::<f64>()?;
                ensure!(number.is_finite(), "expected finite accessibility value");
                match key {
                    "a11y_value" => self.extra_mut().a11y_value = Some(number),
                    "a11y_min" => self.extra_mut().a11y_min = Some(number),
                    _ => self.extra_mut().a11y_max = Some(number),
                }
            }
            "icon" => text!(image, "icon:"),
            "tab_index" => set_extra!(tab_index, value.parse().context("invalid tab index")?),
            "disabled" => self.disabled = value.parse()?,
            "selected" => self.selected = value.parse()?,
            "checked" => {
                let state = check_state(value)?;
                self.checked = state == CheckState::Checked;
                set_extra!(checked_mixed, state == CheckState::Mixed);
            }
            "pressed" => set_extra!(
                pressed,
                if value.is_empty() {
                    None
                } else {
                    Some(check_state(value)?)
                }
            ),
            "invalid" => self.invalid = value.parse()?,
            "modal" => self.modal = value.parse()?,
            "layer" => set_extra!(
                layer,
                match value {
                    "" => None,
                    "modal" => Some(LayerKind::Modal),
                    "non_modal" => Some(LayerKind::NonModal),
                    _ => bail!("invalid layer"),
                }
            ),
            "layer_parent" => text!(layer_parent),
            "layer_trigger" => text!(layer_trigger),
            "outside_pointer" => set_extra!(
                outside_pointer,
                match value {
                    "" => None,
                    "pass" => Some(OutsidePointer::Pass),
                    "block" => Some(OutsidePointer::Block),
                    "ignore" => Some(OutsidePointer::Ignore),
                    _ => bail!("invalid outside pointer policy"),
                }
            ),
            "focus_policy" => set_extra!(
                focus_policy,
                match value {
                    "" => None,
                    "none" => Some(FocusPolicy::None),
                    "restore" => Some(FocusPolicy::Restore),
                    "trap_restore" => Some(FocusPolicy::TrapRestore),
                    _ => bail!("invalid focus policy"),
                }
            ),
            "inert" => set_extra!(inert, value.parse()?),
            "roving" => set_extra!(roving, value.parse()?),
            "prevent_close" => set_extra!(prevent_close, value.parse()?),
            "focus" => self.focus = value.parse()?,
            _ => bail!("unknown UI attribute {key:?}"),
        }
        Ok(())
    }

    pub fn validate_callback(callback: &Value) -> Result<()> {
        ensure!(
            matches!(callback, Value::Closure(_)),
            "expected event callback"
        );
        Ok(())
    }

    pub fn listen(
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hot_and_default_values_leave_extra_absent() -> Result<()> {
        let mut attrs = Attributes::default();
        let mut budget = Budget::new(0, 0)?;
        assert!(attrs.decorations && attrs.drag_ghost);
        assert_eq!(attrs.tab_index, i32::MIN);
        assert!(attrs.extra.is_none());
        for (key, value) in [
            ("decorations", "true"),
            ("drag_ghost", "auto"),
            ("drag_ghost", "true"),
            ("tab_index", "-2147483648"),
            ("a11y_hidden", "false"),
            ("a11y_sort", "none"),
            ("a11y_sort", ""),
            ("role", ""),
            ("canvas", ""),
            ("id", "save"),
        ] {
            attrs.set(key, value, &mut budget)?;
            assert!(attrs.extra.is_none(), "{key}");
        }
        assert_eq!(budget.bytes(), 4);
        let mut flags = Attributes::default();
        for key in [
            "disabled",
            "selected",
            "checked",
            "invalid",
            "modal",
            "selectable",
            "focus",
        ] {
            flags.set(key, "true", &mut budget)?;
            assert!(flags.extra.is_none(), "{key}");
        }
        assert!(!flags.content_changed(&attrs));
        Ok(())
    }

    #[test]
    fn invalid_values_do_not_materialize_extra() -> Result<()> {
        let mut attrs = Attributes::default();
        for (key, value) in [
            ("cursor", "bad-cursor"),
            ("anchor", "top"),
            ("canvas", "invalid"),
            ("direction", "up"),
            ("a11y_hidden", "yes"),
            ("a11y_live", "urgent"),
            ("a11y_sort", "up"),
            ("a11y_labelled_by", "a  b"),
            ("a11y_described_by", "a\tb"),
            ("a11y_controls", " a"),
            ("a11y_active_descendant", "a b"),
            ("a11y_has_popup", "popup"),
            ("a11y_orientation", "diagonal"),
            ("a11y_pos_in_set", "0"),
            ("a11y_set_size", "-1"),
            ("checked", "yes"),
            ("pressed", "on"),
            ("a11y_value", "NaN"),
            ("tab_index", "many"),
        ] {
            assert!(
                attrs.set(key, value, &mut Budget::new(0, 0)?).is_err(),
                "{key}"
            );
            assert!(attrs.extra.is_none(), "{key}");
        }
        let mut full = Budget::new(0, super::super::budget::MAX_BYTES)?;
        assert!(attrs.set("role", "button", &mut full).is_err());
        assert!(attrs.extra.is_none());
        Ok(())
    }

    #[test]
    fn resetting_cold_fields_restores_semantic_equality() -> Result<()> {
        let absent = Attributes::default();
        let mut attrs = Attributes::default();
        let mut budget = Budget::new(0, 0)?;
        attrs.set("image", "photo", &mut budget)?;
        assert!(attrs.content_changed(&absent));
        attrs.set("image", "", &mut budget)?;
        attrs.set("decorations", "false", &mut budget)?;
        assert!(attrs != absent);
        attrs.set("decorations", "true", &mut budget)?;
        for (key, value) in [
            ("layer", "modal"),
            ("layer_parent", "outer"),
            ("layer_trigger", "open"),
            ("outside_pointer", "ignore"),
            ("focus_policy", "none"),
            ("a11y_labelled_by", "a b"),
            ("a11y_described_by", "b"),
            ("a11y_controls", "c"),
            ("a11y_active_descendant", "d"),
            ("a11y_has_popup", "none"),
            ("a11y_orientation", "horizontal"),
            ("a11y_pos_in_set", "1"),
            ("a11y_set_size", "2"),
            ("pressed", "false"),
        ] {
            attrs.set(key, value, &mut budget)?;
            assert!(attrs != absent);
            attrs.set(key, "", &mut budget)?;
            assert!(attrs == absent);
        }
        attrs.set("checked", "mixed", &mut budget)?;
        assert!(!attrs.checked && attrs != absent);
        attrs.set("checked", "false", &mut budget)?;
        assert!(attrs.extra.is_some());
        assert!(attrs == absent && absent == attrs);
        assert!(!absent.content_changed(&attrs));
        assert_eq!(budget.bytes(), 0);
        Ok(())
    }

    #[test]
    fn cold_values_round_trip() -> Result<()> {
        let mut attrs = Attributes::default();
        let mut budget = Budget::new(0, 0)?;
        macro_rules! check {
            ($field:ident, $value:expr, $expected:expr) => {{
                attrs.set(stringify!($field), $value, &mut budget)?;
                assert_eq!(attrs.$field, $expected, "{}", stringify!($field));
            }};
        }
        check!(role, "slider", "slider");
        assert!(attrs.decorations && attrs.drag_ghost);
        assert_eq!(attrs.tab_index, i32::MIN);
        check!(label, "volume", "volume");
        check!(mode, "password", "password");
        check!(spans, "v1;1,b", "v1;1,b");
        check!(scope, "group", "group");
        check!(image, "logo", "logo");
        let canvas = "v1 contain 10 10\nfill evenodd solid 255 M 0 0 L 10 10 L 0 10 Z";
        check!(canvas, canvas, canvas);
        check!(font, "Mono", "Mono");
        check!(direction, "rtl", "rtl");
        check!(locale, "ar", "ar");
        check!(contrast, "high", "high");
        check!(description, "details", "details");
        attrs.set("anchor", "top,start,1,2,true,false,id:trigger", &mut budget)?;
        assert!(matches!(&attrs.anchor, Some((Anchor::Id(id), Placement {
            side: Side::Top, align: Align::Start, gap: 1, padding: 2, flip: true, shift: false
        })) if id == "trigger"));
        check!(anchor_backdrop, "true", true);
        check!(anchor_width, "match", AnchorWidth::Match);
        check!(anchor_max_available_height, "true", true);
        check!(cursor, "grab", Some(Cursor::Grab));
        check!(tab_index, "-1", -1);
        check!(a11y_hidden, "true", true);
        check!(a11y_private, "true", true);
        check!(decorations, "false", false);
        check!(transparent, "true", true);
        check!(window_persist, "true", true);
        check!(drag_region, "true", true);
        check!(drag_source, "true", true);
        check!(drag_ghost, "none", false);
        check!(gesture_scope, "true", true);
        check!(prevent_close, "true", true);
        check!(a11y_level, "2", Some(2));
        check!(a11y_expanded, "false", Some(false));
        check!(a11y_live, "polite", Some(LiveMode::Polite));
        check!(a11y_atomic, "true", Some(true));
        check!(a11y_sort, "ascending", Some(SortMode::Ascending));
        check!(a11y_sort, "none", None);
        check!(a11y_sort, "descending", Some(SortMode::Descending));
        check!(a11y_sort, "other", Some(SortMode::Other));
        check!(a11y_sort, "", None);
        check!(a11y_value, "1.5", Some(1.5));
        check!(a11y_min, "-2", Some(-2.0));
        check!(a11y_max, "3", Some(3.0));
        Ok(())
    }
}

impl Scene {
    pub fn prevent_close(&self) -> bool {
        self.nodes.iter().any(|node| node.attrs.prevent_close)
    }

    fn ancestry(&self, id: NodeId) -> impl Iterator<Item = usize> + '_ {
        std::iter::successors(self.index.get(&id).copied(), |&i| self.nodes[i].parent)
    }

    pub fn blocked(&self, id: NodeId) -> bool {
        if !self.layers.nodes.is_empty()
            && self
                .index
                .get(&id)
                .is_some_and(|&i| self.layers.inert(i) || self.layers.outside_modal(i))
        {
            return true;
        }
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

#[derive(PartialEq, Eq)]
pub(crate) enum DispatchOutcome {
    Continue,
    Prevented,
    TargetGone,
}

impl<B: crate::app::AppBackend> App<B> {
    // A lifecycle receipt is not an input event. Inert exits must still unmount.
    pub(super) fn dispatch_lifecycle_completion(
        &mut self,
        completion: super::animation::LifecycleCompletion,
    ) -> Result<()> {
        let ticket = completion.ticket;
        if self.mount_epoch == ticket.mount_epoch
            && let Some(binding) = self
                .scene
                .node(ticket.owner)
                .and_then(|n| n.attrs.lifecycle())
            && binding.leaving
            && binding.generation == ticket.generation
            && let Some(callback) = &binding.on_complete
        {
            self.vm.begin();
            let msg = self.vm.apply(callback, &[&Value::Int(ticket.generation)])?;
            self.update(msg)?;
        }
        Ok(())
    }

    pub fn dispatch(&mut self, id: NodeId, name: &str, data: &str) -> Result<bool> {
        Ok(self.dispatch_outcome(id, name, data)? != DispatchOutcome::Continue)
    }

    pub(crate) fn dispatch_outcome(
        &mut self,
        id: NodeId,
        name: &str,
        data: &str,
    ) -> Result<DispatchOutcome> {
        self.dispatch_between(id, name, data, |_, _| Ok(false))
    }

    pub(in crate::app) fn dispatch_between(
        &mut self,
        id: NodeId,
        name: &str,
        data: &str,
        between: impl FnOnce(&mut Self, bool) -> Result<bool>,
    ) -> Result<DispatchOutcome> {
        if self.tools.paused() {
            return Ok(DispatchOutcome::Prevented);
        }
        let cleanup = matches!(
            name,
            "blur" | "pointer_leave" | "pointer_cancel" | "drag_cancel" | "drop_leave"
        );
        if self.scene.blocked(id) && (!cleanup || self.scene.node(id).is_none()) {
            return Ok(DispatchOutcome::Prevented);
        }
        let directed = matches!(
            name,
            "pointer_down_outside" | "focus_outside" | "layer_escape"
        );
        // Snapshot only matching listeners before any handler can reorder the tree.
        let mut capture = Vec::new();
        let mut bubble = Vec::new();
        for i in self.scene.ancestry(id) {
            let handlers = &self.scene.nodes[i].attrs.handlers;
            for handler in handlers
                .iter()
                .rev()
                .filter(|h| h.capture && h.matches(name, Some(data)))
            {
                capture.push(handler.callback.clone());
            }
            for handler in handlers
                .iter()
                .filter(|h| !h.capture && h.matches(name, Some(data)))
            {
                bubble.push(handler.callback.clone());
            }
            if directed
                || Some(i) == self.scene.modal
                || self.scene.layers.modal.is_some()
                    && self.scene.nodes[i]
                        .parent
                        .is_none_or(|p| self.scene.layers.outside_modal(p))
                || (self.scene.nodes[i].attrs.gesture_scope
                    && matches!(name, "drag_start" | "drag" | "drag_end" | "drag_cancel"))
            {
                break;
            }
        }
        let payload = (!capture.is_empty() || !bubble.is_empty()).then(|| {
            self.vm.begin();
            Value::string(data)
        });
        capture.reverse();
        let mut between = Some(between);
        for listeners in [&capture, &bubble] {
            for callback in listeners {
                let result = self.vm.apply(callback, &[payload.as_ref().unwrap()])?;
                let Value::Bool(stop) = result.field(1)? else {
                    bail!("event handler returned an invalid stop flag")
                };
                self.update(result.field(0)?.clone())?;
                if *stop {
                    return Ok(DispatchOutcome::Prevented);
                }
            }
            if let Some(run) = between.take() {
                if !directed && !cleanup && !capture.is_empty() {
                    if self.scene.node(id).is_none() {
                        return Ok(DispatchOutcome::TargetGone);
                    }
                    if self.scene.blocked(id) {
                        return Ok(DispatchOutcome::Prevented);
                    }
                }
                if run(self, !capture.is_empty())? {
                    return Ok(DispatchOutcome::Prevented);
                }
            }
        }
        // Closing or making the layer inert isn't preventDefault.
        Ok(if directed {
            DispatchOutcome::Continue
        } else if self.scene.node(id).is_none() {
            DispatchOutcome::TargetGone
        } else if self.scene.blocked(id) {
            DispatchOutcome::Prevented
        } else {
            DispatchOutcome::Continue
        })
    }
}
