mod keyframes;
pub use crate::abi::MotionPropertyTag as MotionProperty;
use crate::{
    Utility,
    abi::{EasingTag, TimingTag},
    decode,
};
pub use keyframes::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Window {
    pub title: String,
    pub width: u16,
    pub height: u16,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Template {
    #[serde(with = "crate::decode::vec")]
    pub styles: Vec<Style>,
    /// Root first, with forward references to branch arms and keyed rows.
    #[serde(with = "crate::decode::vec")]
    pub subs: Vec<SubTemplate>,
    #[serde(default, deserialize_with = "decode::vec")]
    pub keyframes: Vec<KeyframeClip>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SubTemplate {
    pub params: u16,
    #[serde(with = "crate::decode::vec")]
    pub sites: Vec<Site>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Site {
    pub parent: Option<usize>,
    pub content: Content,
    /// Applied from innermost to outermost.
    #[serde(with = "crate::decode::vec")]
    pub modifiers: Vec<Modifier>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FragmentShape {
    Node,
    Children,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AttrSource {
    Static {
        key: String,
        value: String,
    },
    /// Binding returning String.
    Fixed {
        key: String,
        value: usize,
    },
    /// Binding returning glui.Attribute.
    Dynamic(usize),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HandlerSource {
    /// Callback binding returning `fn(String) -> #(Msg, Bool)`.
    Fixed {
        name: String,
        capture: bool,
        callback: usize,
    },
    /// Binding returning `#(String, Bool, fn(String) -> #(Msg, Bool))`.
    Dynamic(usize),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum StyleSource {
    /// Index into `Template::styles`.
    Static(usize),
    /// Binding returning `List(glui/style.Style)`.
    Dynamic(usize),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Modifier {
    Attr(AttrSource),
    Handler(HandlerSource),
    Style(StyleSource),
    Lifecycle(usize),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Content {
    Element {
        kind: Kind,
        /// Base style in `Template::styles`, applied before modifiers.
        style: usize,
        text: String,
        placeholder: String,
        binding: Option<usize>,
        click: Option<usize>,
        input: Option<usize>,
    },
    Fragment {
        slot: usize,
        shape: FragmentShape,
    },
    Branch {
        selector: usize,
        shape: FragmentShape,
        #[serde(with = "crate::decode::vec")]
        arms: Vec<usize>,
    },
    Keyed {
        list: usize,
        row: usize,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    Column,
    Row,
    Button,
    Text,
    Input,
    Surface,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct StyleRule {
    pub states: u8,
    pub min_width: u16,
    pub max_width: Option<u16>,
}

impl StyleRule {
    pub const HOVER: u8 = 1;
    pub const FOCUS: u8 = 2;
    pub const ACTIVE: u8 = 4;
    pub const DISABLED: u8 = 8;
    pub const SELECTED: u8 = 16;
    pub const CHECKED: u8 = 32;
    pub const INVALID: u8 = 64;
    pub const FOCUS_VISIBLE: u8 = 128;

    pub fn and(mut self, name: &str, value: i64) -> Result<Self, &'static str> {
        self.states |= match name {
            "hover" => Self::HOVER,
            "focus" => Self::FOCUS,
            "focus_visible" => Self::FOCUS_VISIBLE,
            "active" => Self::ACTIVE,
            "disabled" => Self::DISABLED,
            "selected" => Self::SELECTED,
            "checked" => Self::CHECKED,
            "invalid" => Self::INVALID,
            "min_width" => {
                self.min_width = self.min_width.max(u16::try_from(value).map_err(|_| RANGE)?);
                0
            }
            "max_width" => {
                let value = u16::try_from(value).map_err(|_| RANGE)?;
                self.max_width = Some(self.max_width.map_or(value, |previous| previous.min(value)));
                0
            }
            _ => return Err("Unknown style rule."),
        };
        Ok(self)
    }

    pub fn matches(self, states: u8, width: f64) -> bool {
        states & self.states == self.states
            && f64::from(self.min_width) <= width
            && self.max_width.is_none_or(|max| width <= f64::from(max))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum StyleField {
    Background,
    TextColor,
    TextSize,
    Weight,
    TextAlign,
    TextWrap,
    Tracking,
    LineHeight,
    Width,
    Height,
    MinWidth,
    MinHeight,
    MaxWidth,
    MaxHeight,
    Aspect,
    PaddingTop,
    PaddingRight,
    PaddingBottom,
    PaddingLeft,
    MarginTop,
    MarginRight,
    MarginBottom,
    MarginLeft,
    GapX,
    GapY,
    Radius,
    Main,
    Cross,
    Grow,
    Shrink,
    Wrap,
    Direction,
    Basis,
    Layout,
    Span,
    Position,
    InsetTop,
    InsetRight,
    InsetBottom,
    InsetLeft,
    Overflow,
    Opacity,
    Border,
    Shadow,
    Gradient,
    Translate,
    Rotate,
    Scale,
    Theme,
    TabularNums,
    Italic,
    BorderTop,
    BorderRight,
    BorderBottom,
    BorderLeft,
    TopColor,
    RightColor,
    BottomColor,
    LeftColor,
    Ring,
    Contact,
    InnerShadow,
    CornerShape,
    InnerBorderTop,
    InnerBorderRight,
    InnerBorderBottom,
    InnerBorderLeft,
    InnerTopColor,
    InnerRightColor,
    InnerBottomColor,
    InnerLeftColor,
    Transition,
    TransitionDelay,
    TranslateInline,
    TransformOrigin,
    EnterFrom,
    ExitTo,
    Animation,
    Flip,
    Reveal,
    Collapse,
    TranslatePercent,
    TranslateInlinePercent,
}

impl MotionProperty {
    pub const COUNT: usize = Self::SCHEMA.constructors.len();

    pub const fn index(self) -> usize {
        self as usize
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct BezierSpec {
    pub x1: u64,
    pub y1: u64,
    pub x2: u64,
    pub y2: u64,
}

impl BezierSpec {
    pub fn new(x1: f64, y1: f64, x2: f64, y2: f64) -> Result<Self, &'static str> {
        if !(0.0..=1.0).contains(&x1)
            || !(0.0..=1.0).contains(&x2)
            || !y1.is_finite()
            || !y2.is_finite()
        {
            return Err("CubicBezier requires finite coordinates and x in 0..=1.");
        }
        let [x1, y1, x2, y2] = [x1, y1, x2, y2].map(|v| if v == 0.0 { 0 } else { v.to_bits() });
        Ok(Self { x1, y1, x2, y2 })
    }

    pub fn as_f64(self) -> (f64, f64, f64, f64) {
        (
            f64::from_bits(self.x1),
            f64::from_bits(self.y1),
            f64::from_bits(self.x2),
            f64::from_bits(self.y2),
        )
    }

    pub fn sample(self, progress: f64) -> f64 {
        fn cubic(t: f64, a: f64, b: f64) -> f64 {
            let u = 1.0 - t;
            3.0 * u * u * t * a + 3.0 * u * t * t * b + t * t * t
        }
        let (a, y1, b, y2) = self.as_f64();
        let x = progress.clamp(0.0, 1.0);
        let (mut low, mut high, mut t) = (0.0, 1.0, x);
        for step in 0..56 {
            let error = cubic(t, a, b) - x;
            if error == 0.0 {
                break;
            }
            if error < 0.0 {
                low = t;
            } else {
                high = t;
            }
            if step < 8 {
                let u = 1.0 - t;
                let slope = 3.0 * (u * u * a + 2.0 * u * t * (b - a) + t * t * (1.0 - b));
                if slope > 1e-7 {
                    let next = t - error / slope;
                    if next > low && next < high {
                        t = next;
                        continue;
                    }
                }
            }
            t = (low + high) * 0.5;
        }
        cubic(t, y1, y2)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum EasingSpec {
    Linear,
    EaseIn,
    EaseOut,
    EaseInOut,
    CubicBezier(BezierSpec),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TimingSpec {
    Tween(u32, EasingSpec),
    Spring(u32),
}

/// The compiler and VM expose the same borrowed constructor representation.
pub trait MotionValue: Sized {
    fn boolean(&self) -> Option<bool>;
    fn record(&self) -> Option<(u16, &[Self])>;
    fn integer(&self) -> Option<i64>;
    fn name(&self) -> Option<&str>;
    fn items(&self) -> Option<impl ExactSizeIterator<Item = &Self>>;
    fn coordinate(&self) -> Option<f64>;
}

#[derive(Clone, Copy)]
pub enum TransitionSetting {
    Timing(TimingSpec),
    Delay(u32),
}

impl TransitionSetting {
    pub fn decode<V: MotionValue>(kind: Utility, value: &V) -> Result<Self, &'static str> {
        const INVALID: &str = "Invalid transition timing.";
        if kind == Utility::TransitionDelay {
            return u32::try_from(value.integer().ok_or(INVALID)?)
                .map(Self::Delay)
                .map_err(|_| "Transition delay must be in 0..=4294967295.");
        }
        if kind != Utility::Transitions {
            return Err(INVALID);
        }
        TimingSpec::decode(value).map(Self::Timing)
    }
}

impl TimingSpec {
    pub fn duration_ms(self) -> u32 {
        match self {
            Self::Tween(ms, _) | Self::Spring(ms) => ms,
        }
    }

    pub fn valid(self) -> bool {
        if let Self::Tween(_, EasingSpec::CubicBezier(curve)) = self {
            let (x1, y1, x2, y2) = curve.as_f64();
            BezierSpec::new(x1, y1, x2, y2) == Ok(curve)
        } else {
            true
        }
    }

    fn decode(value: &impl MotionValue) -> Result<Self, &'static str> {
        const INVALID: &str = "Invalid transition timing.";
        let (tag, args) = value.record().ok_or(INVALID)?;
        let kind = TimingTag::decode(tag, args.len()).ok_or(INVALID)?;
        let ms = u32::try_from(args[0].integer().ok_or(INVALID)?.max(0)).map_err(|_| RANGE)?;
        Ok(match kind {
            TimingTag::Spring => TimingSpec::Spring(ms),
            TimingTag::Tween => {
                let (tag, fields) = args[1].record().ok_or(INVALID)?;
                let easing = match EasingTag::decode(tag, fields.len()).ok_or(INVALID)? {
                    EasingTag::Linear => EasingSpec::Linear,
                    EasingTag::EaseIn => EasingSpec::EaseIn,
                    EasingTag::EaseOut => EasingSpec::EaseOut,
                    EasingTag::EaseInOut => EasingSpec::EaseInOut,
                    EasingTag::CubicBezier => {
                        let coord = |i: usize| fields[i].coordinate().ok_or(INVALID);
                        EasingSpec::CubicBezier(BezierSpec::new(
                            coord(0)?,
                            coord(1)?,
                            coord(2)?,
                            coord(3)?,
                        )?)
                    }
                };
                TimingSpec::Tween(ms, easing)
            }
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RevealAxisSpec {
    Vertical,
    Horizontal,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum StyleValue {
    Number(StyleField, [i32; 4]),
    ColorToken(StyleField, String),
    Token(String, u32),
    TokenRgba(String, u32),
    Tint(StyleField, String, u8, i16, i16),
    Corners([u16; 4]),
    Layer(StyleField, [i16; 4], u32),
    Transition(MotionProperty, TimingSpec),
    TransitionDelay(MotionProperty, u32),
    TransformOrigin(OriginSpec),
    EnterFrom(KeyValueSpec, TimingSpec),
    ExitTo(KeyValueSpec, TimingSpec),
    Animation(ClipRef, PlaybackSpec),
    Flip(TimingSpec),
    Reveal(bool, RevealAxisSpec, TimingSpec),
    Collapse(bool, TimingSpec),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Declaration {
    pub rule: StyleRule,
    pub value: StyleValue,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Style {
    #[serde(deserialize_with = "decode::vec")]
    pub declarations: Vec<Declaration>,
}

const RANGE: &str = "Native style value is out of range.";
const RGB: i64 = 0xff_ffff;

impl StyleValue {
    pub fn field(&self) -> Option<StyleField> {
        match self {
            Self::Token(..) | Self::TokenRgba(..) => None,
            Self::Corners(_) => Some(StyleField::Radius),
            Self::Transition(..) => Some(StyleField::Transition),
            Self::TransitionDelay(..) => Some(StyleField::TransitionDelay),
            Self::TransformOrigin(_) => Some(StyleField::TransformOrigin),
            Self::EnterFrom(..) => Some(StyleField::EnterFrom),
            Self::ExitTo(..) => Some(StyleField::ExitTo),
            Self::Animation(..) => Some(StyleField::Animation),
            Self::Flip(_) => Some(StyleField::Flip),
            Self::Reveal(..) => Some(StyleField::Reveal),
            Self::Collapse(..) => Some(StyleField::Collapse),
            Self::Number(field, ..)
            | Self::ColorToken(field, ..)
            | Self::Tint(field, ..)
            | Self::Layer(field, ..) => Some(*field),
        }
    }

    pub fn cmp_key(&self, other: &Self) -> std::cmp::Ordering {
        use StyleValue::*;
        match (self, other) {
            (Token(a, _) | TokenRgba(a, _), Token(b, _) | TokenRgba(b, _)) => a.cmp(b),
            (EnterFrom(a, _), EnterFrom(b, _)) | (ExitTo(a, _), ExitTo(b, _)) => {
                a.property().cmp(&b.property())
            }
            (Transition(a, _), Transition(b, _))
            | (TransitionDelay(a, _), TransitionDelay(b, _)) => a.cmp(b),
            _ => self.field().cmp(&other.field()),
        }
    }
}

// Longhands share cascade keys with the corresponding side of a shorthand.
const SIDES: [(StyleField, StyleField); 4] = [
    (StyleField::BorderTop, StyleField::TopColor),
    (StyleField::BorderRight, StyleField::RightColor),
    (StyleField::BorderBottom, StyleField::BottomColor),
    (StyleField::BorderLeft, StyleField::LeftColor),
];

const INNER_SIDES: [(StyleField, StyleField); 4] = [
    (StyleField::InnerBorderTop, StyleField::InnerTopColor),
    (StyleField::InnerBorderRight, StyleField::InnerRightColor),
    (StyleField::InnerBorderBottom, StyleField::InnerBottomColor),
    (StyleField::InnerBorderLeft, StyleField::InnerLeftColor),
];

fn sides(role: &str) -> Option<&'static [(StyleField, StyleField)]> {
    Some(match role {
        "border" => &SIDES,
        "border_top" => &SIDES[..1],
        "border_right" => &SIDES[1..2],
        "border_bottom" => &SIDES[2..3],
        "border_left" => &SIDES[3..],
        "inner_border" => &INNER_SIDES,
        "inner_border_top" => &INNER_SIDES[..1],
        "inner_border_right" => &INNER_SIDES[1..2],
        "inner_border_bottom" => &INNER_SIDES[2..3],
        "inner_border_left" => &INNER_SIDES[3..],
        _ => return None,
    })
}

impl Style {
    pub fn push_transition(
        &mut self,
        rule: StyleRule,
        property: &impl MotionValue,
        setting: TransitionSetting,
    ) -> Result<(), &'static str> {
        let property = property
            .record()
            .and_then(|(tag, args)| MotionProperty::decode(tag, args.len()))
            .ok_or("Invalid transition property.")?;
        self.push(
            rule,
            match setting {
                TransitionSetting::Timing(timing) => StyleValue::Transition(property, timing),
                TransitionSetting::Delay(ms) => StyleValue::TransitionDelay(property, ms),
            },
        );
        Ok(())
    }

    /// Merge a declaration using the same precedence as a style utility.
    pub fn push(&mut self, rule: StyleRule, value: StyleValue) {
        // Independent fields commute. Within one field the last matching rule
        // wins, with conditional rules layered on top of the base declaration.
        let declarations = &mut self.declarations;
        let lo = declarations.partition_point(|d| d.value.cmp_key(&value).is_lt());
        let hi = declarations.partition_point(|d| !d.value.cmp_key(&value).is_gt());
        if let Some(old) = (lo..hi).find(|&i| declarations[i].rule == rule) {
            if rule == StyleRule::default() || old + 1 == hi {
                declarations[old].value = value;
                return;
            }
            declarations.remove(old);
            declarations.insert(hi - 1, Declaration { rule, value });
        } else {
            let index = if rule == StyleRule::default() { lo } else { hi };
            declarations.insert(index, Declaration { rule, value });
        }
    }

    pub fn legacy(
        &mut self,
        utility: Utility,
        value: i64,
        rule: StyleRule,
    ) -> Result<(), &'static str> {
        let name = match utility {
            Utility::Padding => "padding",
            Utility::Gap => "gap",
            Utility::Width => "width",
            Utility::Height => "height",
            Utility::Radius => "radius",
            Utility::TextSize => "text_size",
            Utility::TextColor => "text_color",
            Utility::Background => "background",
            Utility::Start => "start",
            _ => return Err("Expected a simple style utility."),
        };
        self.property(rule, name, [value, 0, 0, 0])
    }

    pub fn token(&mut self, rule: StyleRule, name: &str, rgb: i64) -> Result<(), &'static str> {
        if !(0..=RGB).contains(&rgb) {
            return Err(RANGE);
        }
        self.push(rule, StyleValue::Token(name.to_owned(), rgb as u32));
        Ok(())
    }

    pub fn color_token(
        &mut self,
        rule: StyleRule,
        role: &str,
        name: &str,
    ) -> Result<(), &'static str> {
        self.tint(rule, role, name, 100, -2, 0)
    }

    pub fn token_rgba(
        &mut self,
        rule: StyleRule,
        name: &str,
        rgba: i64,
    ) -> Result<(), &'static str> {
        self.push(
            rule,
            StyleValue::TokenRgba(name.into(), u32::try_from(rgba).map_err(|_| RANGE)?),
        );
        Ok(())
    }

    pub fn tint(
        &mut self,
        rule: StyleRule,
        role: &str,
        name: &str,
        percent: i64,
        width: i64,
        offset: i64,
    ) -> Result<(), &'static str> {
        if !(0..=100).contains(&percent)
            || !(-2..=32767).contains(&width)
            || !(-1..=32767).contains(&offset)
        {
            return Err(RANGE);
        }
        let color = |field| {
            if percent == 100 && field != StyleField::Ring {
                StyleValue::ColorToken(field, name.into())
            } else {
                StyleValue::Tint(
                    field,
                    name.into(),
                    percent as u8,
                    width as i16,
                    offset as i16,
                )
            }
        };
        if let Some(edges) = sides(role) {
            for &(w, c) in edges {
                if width != -2 {
                    self.push(rule, StyleValue::Number(w, [width as i32, 0, 0, 0]));
                }
                self.push(rule, color(c));
            }
            return Ok(());
        }
        let field = match role {
            "background" => StyleField::Background,
            "text_color" => StyleField::TextColor,
            "ring" if width >= 0 => StyleField::Ring,
            _ => return Err("Unknown palette color role."),
        };
        self.push(rule, color(field));
        Ok(())
    }

    pub fn shadow_layer(
        &mut self,
        rule: StyleRule,
        utility: Utility,
        args: [i64; 4],
        rgba: i64,
    ) -> Result<(), &'static str> {
        let field = match utility {
            Utility::Outset => StyleField::Shadow,
            Utility::Contact => StyleField::Contact,
            Utility::InsetShadow => StyleField::InnerShadow,
            _ => return Err("Expected a shadow layer."),
        };
        if args[2] < 0 || args.iter().any(|n| !(-32767..=32767).contains(n)) {
            return Err(RANGE);
        }
        self.push(
            rule,
            StyleValue::Layer(
                field,
                args.map(|n| n as i16),
                u32::try_from(rgba).map_err(|_| RANGE)?,
            ),
        );
        Ok(())
    }

    pub fn property(
        &mut self,
        rule: StyleRule,
        name: &str,
        args: [i64; 4],
    ) -> Result<(), &'static str> {
        use StyleField::*;
        let [a, b, c, d] = args;
        let within = |value: i64, min, max| (min..=max).contains(&value);
        let px = |value| within(value, 0, 32767);
        let offset = |value| within(value, -32767, 32767);
        let rgb = |value| within(value, 0, RGB);
        let rgba = |value| u32::try_from(value).is_ok();
        if let Some(edges) = sides(name) {
            // -1 is a device hairline; -2 changes only the paint.
            let packed = match c {
                0 if rgb(b) => (b << 8) | 255,
                1 if rgba(b) => b,
                _ => return Err(RANGE),
            };
            if !(-2..=32767).contains(&a) {
                return Err(RANGE);
            }
            for &(w, color) in edges {
                if a != -2 {
                    self.push(rule, StyleValue::Number(w, [a as i32, 0, 0, 0]));
                }
                self.push(rule, StyleValue::Number(color, [packed as i32, 0, 0, 0]));
            }
            return Ok(());
        }
        if name == "corners" && args.iter().all(|&v| px(v)) {
            self.push(rule, StyleValue::Corners(args.map(|v| v as u16)));
            return Ok(());
        }
        let mut insert = |field, args| self.push(rule, StyleValue::Number(field, args));
        let one = [a as i32, 0, 0, 0];
        let field = match name {
            "padding" | "padding_x" | "padding_y" | "padding_sides" | "margin" | "margin_x"
            | "margin_y" | "margin_sides" | "inset" => {
                let edges: &[(StyleField, i64)] = match name {
                    "padding" => &[
                        (PaddingTop, a),
                        (PaddingRight, a),
                        (PaddingBottom, a),
                        (PaddingLeft, a),
                    ],
                    "padding_x" => &[(PaddingRight, a), (PaddingLeft, a)],
                    "padding_y" => &[(PaddingTop, a), (PaddingBottom, a)],
                    "padding_sides" => &[
                        (PaddingTop, a),
                        (PaddingRight, b),
                        (PaddingBottom, c),
                        (PaddingLeft, d),
                    ],
                    "margin" => &[
                        (MarginTop, a),
                        (MarginRight, a),
                        (MarginBottom, a),
                        (MarginLeft, a),
                    ],
                    "margin_x" => &[(MarginRight, a), (MarginLeft, a)],
                    "margin_y" => &[(MarginTop, a), (MarginBottom, a)],
                    "margin_sides" => &[
                        (MarginTop, a),
                        (MarginRight, b),
                        (MarginBottom, c),
                        (MarginLeft, d),
                    ],
                    _ => &[
                        (InsetTop, a),
                        (InsetRight, b),
                        (InsetBottom, c),
                        (InsetLeft, d),
                    ],
                };
                let valid = if name.starts_with("padding") {
                    &px as &dyn Fn(i64) -> bool
                } else {
                    &offset
                };
                if edges.iter().any(|&(_, n)| !valid(n)) {
                    return Err(RANGE);
                }
                for &(edge, n) in edges {
                    insert(edge, [n as i32, 0, 0, 0]);
                }
                return Ok(());
            }
            "gap" if px(a) => {
                insert(GapX, one);
                insert(GapY, one);
                return Ok(());
            }
            "start" => {
                for field in [Main, TextAlign] {
                    insert(field, [1, 0, 0, 0]);
                }
                return Ok(());
            }
            "bg_rgba" | "text_rgba" if rgba(a) => {
                insert(
                    if name == "bg_rgba" {
                        Background
                    } else {
                        TextColor
                    },
                    [a as i32, 1, 0, 0],
                );
                return Ok(());
            }
            "tabular_nums" if within(a, 0, 1) => TabularNums,
            "italic" if within(a, 0, 1) => Italic,
            "ring" if px(a) && within(b, -1, 32767) && rgba(c) => Ring,
            "gradient_rgba" if rgba(a) && rgba(b) && offset(c) => {
                insert(Gradient, [a as i32, b as i32, c as i32, 1]);
                return Ok(());
            }
            "background" if rgb(a) => Background,
            "text_color" if rgb(a) => TextColor,
            "text_size" if within(a, 1, 512) => TextSize,
            "weight" if within(a, 1, 1000) => Weight,
            "text_align" if within(a, 1, 3) => TextAlign,
            "text_wrap" if within(a, 0, 2) => TextWrap,
            "tracking" if within(a, -1000, 1000) => Tracking,
            "line_height" if within(a, 1, 500) => LineHeight,
            "width" | "height" | "min_width" | "max_width" | "min_height" | "max_height"
                if px(a) && within(b, 0, 1) =>
            {
                match name {
                    "width" => Width,
                    "height" => Height,
                    "min_width" => MinWidth,
                    "min_height" => MinHeight,
                    "max_width" => MaxWidth,
                    _ => MaxHeight,
                }
            }
            "aspect" if within(a, 1, 32767) && within(b, 1, 32767) => Aspect,
            "gap_x" if px(a) => GapX,
            "gap_y" if px(a) => GapY,
            "radius" if px(a) => Radius,
            "corner_shape" if within(a, 0, 1) => CornerShape,
            "corner_shape" => return Err(RANGE),
            "main" if within(a, 1, 5) => Main,
            "cross" if within(a, 1, 5) => Cross,
            "grow" if within(a, 0, 100) => Grow,
            "shrink" if within(a, 0, 100) => Shrink,
            "wrap" if within(a, 0, 2) => Wrap,
            "direction" if within(a, 1, 4) => Direction,
            "basis" if px(a) && within(b, 0, 1) => Basis,
            "layout" if within(a, 0, 65) => Layout,
            "span" if within(a, 1, 64) => Span,
            "position" if within(a, 0, 1) => Position,
            "top" if offset(a) => InsetTop,
            "right" if offset(a) => InsetRight,
            "bottom" if offset(a) => InsetBottom,
            "left" if offset(a) => InsetLeft,
            "overflow" if within(a, 0, 2) => Overflow,
            "opacity" if within(a, 0, 100) => Opacity,
            "shadow" if offset(a) && offset(b) && px(c) && rgb(d) => Shadow,
            "gradient" if rgb(a) && rgb(b) => Gradient,
            "translate" if offset(a) && offset(b) => Translate,
            "translate_inline" if offset(a) => TranslateInline,
            "translate_percent" if offset(a) && offset(b) => TranslatePercent,
            "translate_inline_percent" if offset(a) => TranslateInlinePercent,
            "rotate" if offset(a) => Rotate,
            "scale" if within(a, 0, 1000) => Scale,
            "theme" if within(a, 0, 2) => Theme,
            _ => return Err("Unknown style property or invalid style value."),
        };
        let args = match field {
            Width | Height | MinWidth | MinHeight | MaxWidth | MaxHeight | Basis | Aspect
            | Gradient | Translate | TranslatePercent => [a as i32, b as i32, 0, 0],
            Shadow | Ring => args.map(|n| n as i32),
            _ => one,
        };
        insert(field, args);
        Ok(())
    }
}
