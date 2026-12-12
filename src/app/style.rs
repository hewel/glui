use std::{
    borrow::Cow,
    cell::RefCell,
    collections::{HashMap, hash_map::DefaultHasher},
    hash::{Hash, Hasher},
    rc::{Rc, Weak},
};

use anyhow::{Context, Result, bail, ensure};
use peniko::Color;
use ui_bytecode::{StyleField, StyleRule, StyleValue, Utility};
use ui_vm::Value;

use super::budget::Budget;

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Style(Rc<InternedStyle>);

#[derive(PartialEq, Eq)]
struct InternedStyle {
    raw: ui_bytecode::Style,
    text_bytes: usize,
    state_mask: u8,
}

#[derive(Default)]
struct Styles {
    buckets: HashMap<u64, Vec<Weak<InternedStyle>>>,
    misses: u8,
}

thread_local! {
    static STYLES: RefCell<Styles> = RefCell::default();
}

fn intern(raw: Cow<'_, ui_bytecode::Style>) -> Style {
    let mut hasher = DefaultHasher::new();
    raw.hash(&mut hasher);
    let key = hasher.finish();
    STYLES.with_borrow_mut(|pool| {
        let bucket = pool.buckets.entry(key).or_default();
        bucket.retain(|item| item.strong_count() != 0);
        if let Some(item) = bucket
            .iter()
            .filter_map(Weak::upgrade)
            .find(|item| item.raw == *raw)
        {
            return Style(item);
        }
        let item = Rc::new(InternedStyle {
            text_bytes: retained_text_bytes(&raw),
            state_mask: raw
                .declarations
                .iter()
                .fold(0, |mask, d| mask | d.rule.states),
            raw: raw.into_owned(),
        });
        bucket.push(Rc::downgrade(&item));
        pool.misses = pool.misses.wrapping_add(1);
        if pool.misses == 0 {
            pool.buckets.retain(|_, bucket| {
                bucket.retain(|item| item.strong_count() != 0);
                !bucket.is_empty()
            });
        }
        Style(item)
    })
}

impl From<ui_bytecode::Style> for Style {
    fn from(raw: ui_bytecode::Style) -> Self {
        intern(Cow::Owned(raw))
    }
}

impl From<&ui_bytecode::Style> for Style {
    fn from(raw: &ui_bytecode::Style) -> Self {
        intern(Cow::Borrowed(raw))
    }
}

pub(super) fn retained_text_bytes(style: &ui_bytecode::Style) -> usize {
    style
        .declarations
        .iter()
        .map(|declaration| match &declaration.value {
            StyleValue::Token(name, _) | StyleValue::ColorToken(_, name) => name.len(),
            StyleValue::Number(..) => 0,
        })
        .sum()
}

pub(super) fn apply_styles<'a>(
    layers: impl IntoIterator<Item = &'a Value>,
    budget: &mut Budget,
) -> Result<Style> {
    let mut style = ui_bytecode::Style::default();
    let previous = budget.bytes();
    for layer in layers {
        apply(&mut style, layer, StyleRule::default(), 0, budget)?;
    }
    let style = Style::from(style);
    // Repeated declarations were charged before copying; only the final ones
    // remain part of the scene.
    budget.replace_bytes(budget.bytes() - previous, style.text_bytes())?;
    Ok(style)
}

fn apply(
    style: &mut ui_bytecode::Style,
    value: &Value,
    rule: StyleRule,
    depth: usize,
    budget: &mut Budget,
) -> Result<()> {
    ensure!(depth < 128, "style rule nesting exceeds 128 levels");
    for attr in value.list_iter()? {
        budget.charge_style_work(1)?;
        let Value::Variant(v) = attr else {
            bail!("expected a style utility")
        };
        let utility = Utility::get(v.tag).context("unknown style utility")?;
        ensure!(
            v.fields.len() == Utility::ABI[usize::from(v.tag)].1,
            "invalid style arity"
        );
        let f = &v.fields;
        let error = anyhow::Error::msg;
        if !matches!(utility, Utility::Hover | Utility::Rule) {
            // Inserting a declaration can scan and move existing declarations.
            budget.charge_style_work(style.declarations.len())?;
        }
        match utility {
            Utility::Hover => apply(
                style,
                &f[0],
                rule.and("hover", 0).map_err(error)?,
                depth + 1,
                budget,
            )?,
            Utility::Rule => apply(
                style,
                &f[2],
                rule.and(f[0].text()?, f[1].int()?).map_err(error)?,
                depth + 1,
                budget,
            )?,
            Utility::Property => style
                .property(
                    rule,
                    f[0].text()?,
                    [f[1].int()?, f[2].int()?, f[3].int()?, f[4].int()?],
                )
                .map_err(error)?,
            Utility::Token => {
                let name = f[0].text()?;
                charge_token_name(budget, name)?;
                style.token(rule, name, f[1].int()?).map_err(error)?;
            }
            Utility::ColorToken => {
                let name = f[1].text()?;
                charge_token_name(budget, name)?;
                style.color_token(rule, f[0].text()?, name).map_err(error)?;
            }
            other => style
                .legacy(
                    other,
                    f.first().map(Value::int).transpose()?.unwrap_or(0),
                    rule,
                )
                .map_err(error)?,
        }
    }
    Ok(())
}

fn charge_token_name(budget: &mut Budget, name: &str) -> Result<()> {
    budget.charge_style_work(name.len().div_ceil(64))?;
    budget.charge_bytes(name.len())
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum Dimension {
    #[default]
    Auto,
    Px(f32),
    Percent(f32),
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum TextAlign {
    Left,
    #[default]
    Center,
    Right,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum TextWrap {
    #[default]
    Auto,
    NoWrap,
    Wrap,
    Truncate,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum Overflow {
    #[default]
    Visible,
    Clip,
    Scroll,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Edges {
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub left: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct TextStyle {
    pub font: Option<usize>,
    pub locale: Option<parley::Language>,
    pub base_direction: parley::BaseDirection,
    pub size: f32,
    pub weight: f32,
    pub tracking: f32,
    pub line_height: Option<f32>,
    pub align: TextAlign,
    pub wrap: TextWrap,
}

impl TextStyle {
    fn inherited(self) -> Self {
        Self {
            align: TextAlign::default(),
            wrap: TextWrap::default(),
            ..self
        }
    }
}

impl Default for TextStyle {
    fn default() -> Self {
        Self {
            font: None,
            locale: None,
            base_direction: parley::BaseDirection::Auto,
            size: 16.0,
            weight: 400.0,
            tracking: 0.0,
            line_height: None,
            align: TextAlign::Center,
            wrap: TextWrap::Auto,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Resolved {
    pub rtl: bool,
    pub high_contrast: bool,
    pub bg: Option<Color>,
    pub ink: Option<Color>,
    pub text: TextStyle,
    pub width: Dimension,
    pub height: Dimension,
    pub min_width: Dimension,
    pub min_height: Dimension,
    pub max_width: Dimension,
    pub max_height: Dimension,
    pub aspect: Option<f32>,
    pub padding: Edges,
    pub margin: Edges,
    pub gap_x: f32,
    pub gap_y: f32,
    pub radius: f32,
    pub main: u8,
    pub cross: u8,
    pub grow: f32,
    pub shrink: f32,
    pub wrap: u8,
    pub direction: u8,
    pub basis: Dimension,
    pub grid: u16,
    pub stack: bool,
    pub span: u16,
    pub absolute: bool,
    pub inset: [Option<f32>; 4],
    pub overflow: Overflow,
    pub opacity: Option<f32>,
    pub border: Option<(f32, Color)>,
    pub shadow: Option<(f32, f32, f32, Color)>,
    pub gradient: Option<(Color, Color)>,
    pub translate: (f32, f32),
    pub rotate: f32,
    pub scale: Option<f32>,
    pub active_rule: bool,
    pub focus_rule: bool,
    pub palette: Palette,
    surface: Option<Color>,
    pub canvas: Option<Color>,
}

impl Resolved {
    // Inspector output is also a JSON input to the Gleam debugger. Do not
    // serialize a copy of the inherited palette or font internals per node.
    pub(super) fn describe(&self) -> String {
        use std::fmt::Write;
        let mut out = String::with_capacity(128);
        let p = self.padding;
        let _ = write!(
            out,
            "{:?} × {:?}  ·  padding {} {} {} {}  ·  gap {} {}\n{}px / {}  {:?} {:?}",
            self.width,
            self.height,
            p.top,
            p.right,
            p.bottom,
            p.left,
            self.gap_x,
            self.gap_y,
            self.text.size,
            self.text.weight,
            self.text.align,
            self.text.wrap
        );
        let color = |c: Color| {
            let c = c.to_rgba8();
            u32::from_be_bytes([c.r, c.g, c.b, c.a])
        };
        if let Some(ink) = self.ink {
            let _ = write!(out, "  text #{:08x}", color(ink));
        }
        if let Some(bg) = self.bg {
            let _ = write!(out, "  bg #{:08x}", color(bg));
        }
        if let Some((size, c)) = self.border {
            let _ = write!(out, "  border {size}px #{:08x}", color(c));
        }
        if self.radius > 0.0 {
            let _ = write!(out, "  radius {}", self.radius);
        }
        if self.rtl {
            out.push_str("  RTL");
        }
        if self.high_contrast {
            out.push_str("  high contrast");
        }
        if self.overflow != Overflow::Visible {
            let _ = write!(out, "  {:?}", self.overflow);
        }
        if self.grid > 0 {
            let _ = write!(out, "  grid {}", self.grid);
        }
        if self.stack {
            out.push_str("  stack");
        }
        if let Some(opacity) = self.opacity {
            let _ = write!(out, "  opacity {opacity}");
        }
        if self.translate != (0.0, 0.0) || self.rotate != 0.0 || self.scale.is_some() {
            let _ = write!(
                out,
                "  translate {:?}  rotate {}  scale {}",
                self.translate,
                self.rotate,
                self.scale.unwrap_or(1.0)
            );
        }
        out
    }

    pub fn surface(&self) -> Color {
        self.surface.unwrap_or(Color::WHITE)
    }

    pub fn inherits_like(&self, other: &Self) -> bool {
        self.palette == other.palette
            && self.surface == other.surface
            && self.ink == other.ink
            && self.text.inherited() == other.text.inherited()
            && self.rtl == other.rtl
            && self.high_contrast == other.high_contrast
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Palette {
    dark: bool,
    overrides: Option<Rc<HashMap<String, Color>>>,
}

impl Palette {
    pub fn color(&self, name: &str) -> Option<Color> {
        if let Some(color) = self.overrides.as_ref().and_then(|tokens| tokens.get(name)) {
            return Some(*color);
        }
        let (light, dark) = match name {
            "surface" => (0xf5f6f1, 0x172321),
            "panel" => (0xffffff, 0x21312f),
            "text" => (0x172f2a, 0xe7efea),
            "muted" => (0x4c635b, 0xa5b9b0),
            "accent" => (0x006b5a, 0x83d5c2),
            "on_accent" => (0xffffff, 0x152c25),
            "border" => (0xc0cbc4, 0x536961),
            "danger" => (0x9e322d, 0xffb1aa),
            "selection" => (0xa6d9ce, 0x3f7066),
            "subtle" => (0xedf1eb, 0x1b2927),
            "disabled" => (0xe4ebe5, 0x30413d),
            "accent_hover" => (0x194b41, 0xa0e6d5),
            "accent_pressed" => (0x153e36, 0xb9f1e3),
            "control_pressed" => (0xc4d6cc, 0x446259),
            "success_surface" => (0xe7f0e8, 0x243f33),
            "success_ink" => (0x265846, 0xbbebd0),
            "warning_surface" => (0xf7efd9, 0x423721),
            "warning_ink" => (0x71531b, 0xffdda0),
            "danger_surface" => (0xf8ebe7, 0x482e2c),
            _ => return None,
        };
        Some(rgb(if self.dark { dark } else { light }))
    }
}

impl Style {
    pub(super) fn text_bytes(&self) -> usize {
        self.0.text_bytes
    }

    /// Pseudo-states with declarations that can match at this viewport width.
    pub(super) fn state_mask(&self, width: f64) -> u8 {
        let all = self.0.state_mask;
        if all == 0 {
            return 0;
        }
        let mut mask = 0;
        for declaration in &self.0.raw.declarations {
            if declaration.rule.states != 0 && declaration.rule.matches(all, width) {
                mask |= declaration.rule.states;
                if mask == all {
                    break;
                }
            }
        }
        mask
    }

    pub fn resolve(
        &self,
        parent: Option<&Resolved>,
        states: u8,
        width: f64,
        system_dark: bool,
    ) -> Resolved {
        use StyleField::*;
        let mut result = Resolved::default();
        if let Some(parent) = parent {
            result.palette = parent.palette.clone();
            result.surface = parent.surface;
            result.ink = parent.ink;
            result.text = parent.text.inherited();
            result.rtl = parent.rtl;
            result.high_contrast = parent.high_contrast;
        }
        let mut bg_token = None;
        let mut ink_token = None;
        // Each property is contiguous; base first in the cascade, followed by
        // matching rules in author order regardless of where base was written.
        for group in self
            .0
            .raw
            .declarations
            .chunk_by(|a, b| match (&a.value, &b.value) {
                (StyleValue::Token(a, _), StyleValue::Token(b, _)) => a == b,
                (
                    StyleValue::Number(a, _) | StyleValue::ColorToken(a, _),
                    StyleValue::Number(b, _) | StyleValue::ColorToken(b, _),
                ) => a == b,
                _ => false,
            })
        {
            let winner = group
                .iter()
                .filter(|d| d.rule.matches(states, width))
                .max_by_key(|d| d.rule != StyleRule::default());
            let Some(winner) = winner else { continue };
            result.active_rule |= winner.rule.states & StyleRule::ACTIVE != 0;
            result.focus_rule |= winner.rule.states & (StyleRule::FOCUS | StyleRule::FOCUS_VISIBLE)
                != 0
                && matches!(
                    winner.value,
                    StyleValue::Number(Border | Background | Gradient, _)
                        | StyleValue::ColorToken(Background, _)
                );
            let (field, [a, b, c, d]) = match &winner.value {
                StyleValue::Number(field, args) => (*field, *args),
                StyleValue::Token(name, color) => {
                    let overrides = result.palette.overrides.get_or_insert_with(Rc::default);
                    if overrides.get(name) != Some(&rgb(*color)) {
                        Rc::make_mut(overrides).insert(name.clone(), rgb(*color));
                    }
                    continue;
                }
                StyleValue::ColorToken(field, name) => {
                    match field {
                        Background => bg_token = Some(name),
                        TextColor => ink_token = Some(name),
                        _ => (),
                    }
                    continue;
                }
            };
            let n = a as f32;
            let dimension = || {
                if b == 1 {
                    Dimension::Percent(n / 100.0)
                } else {
                    Dimension::Px(n)
                }
            };
            match field {
                Background => result.bg = Some(rgb(a as u32)),
                TextColor => result.ink = Some(rgb(a as u32)),
                TextSize => result.text.size = n,
                Weight => result.text.weight = n,
                TextAlign => {
                    result.text.align = match a {
                        1 => self::TextAlign::Left,
                        3 => self::TextAlign::Right,
                        _ => self::TextAlign::Center,
                    }
                }
                TextWrap => {
                    result.text.wrap = match a {
                        0 => self::TextWrap::NoWrap,
                        2 => self::TextWrap::Truncate,
                        _ => self::TextWrap::Wrap,
                    }
                }
                Tracking => result.text.tracking = n / 1000.0,
                LineHeight => result.text.line_height = Some(n / 100.0),
                Width => result.width = dimension(),
                Height => result.height = dimension(),
                MinWidth => result.min_width = dimension(),
                MinHeight => result.min_height = dimension(),
                MaxWidth => result.max_width = dimension(),
                MaxHeight => result.max_height = dimension(),
                Aspect => result.aspect = Some(n / b as f32),
                PaddingTop => result.padding.top = n,
                PaddingRight => result.padding.right = n,
                PaddingBottom => result.padding.bottom = n,
                PaddingLeft => result.padding.left = n,
                MarginTop => result.margin.top = n,
                MarginRight => result.margin.right = n,
                MarginBottom => result.margin.bottom = n,
                MarginLeft => result.margin.left = n,
                GapX => result.gap_x = n,
                GapY => result.gap_y = n,
                Radius => result.radius = n,
                Main => result.main = a as u8,
                Cross => result.cross = a as u8,
                Grow => result.grow = n,
                Shrink => result.shrink = n,
                Wrap => result.wrap = a as u8,
                Direction => result.direction = a as u8,
                Basis => result.basis = dimension(),
                Layout => {
                    result.stack = a == 65;
                    result.grid = if result.stack { 1 } else { a as u16 };
                }
                Span => result.span = a as u16,
                Position => result.absolute = a != 0,
                InsetTop => result.inset[0] = Some(n),
                InsetRight => result.inset[1] = Some(n),
                InsetBottom => result.inset[2] = Some(n),
                InsetLeft => result.inset[3] = Some(n),
                Overflow => {
                    result.overflow = match a {
                        1 => self::Overflow::Clip,
                        2 => self::Overflow::Scroll,
                        _ => self::Overflow::Visible,
                    }
                }
                Opacity => result.opacity = (a != 100).then_some(n / 100.0),
                Border => result.border = (a > 0).then(|| (n, rgb(b as u32))),
                Shadow => result.shadow = Some((n, b as f32, c as f32, rgb(d as u32))),
                Gradient => result.gradient = Some((rgb(a as u32), rgb(b as u32))),
                Translate => result.translate = (n, b as f32),
                Rotate => result.rotate = n,
                Scale => result.scale = Some(n / 100.0),
                Theme => {
                    result.palette.dark = match a {
                        1 => false,
                        2 => true,
                        _ => system_dark,
                    };
                    if parent.is_none() {
                        result.canvas = result.palette.color("surface");
                        result.surface = result.canvas;
                    }
                }
            }
        }
        if let Some(name) = bg_token {
            result.bg = result.palette.color(name);
        }
        if let Some(color) = ink_token.and_then(|name| result.palette.color(name)) {
            result.ink = Some(color);
        }
        if let Some((first, _)) = result.gradient {
            result.surface = Some(first);
        } else if let Some(bg) = result.bg {
            result.surface = Some(bg);
        }
        result
    }
}

fn rgb(value: u32) -> Color {
    let [_, r, g, b] = value.to_be_bytes();
    Color::from_rgb8(r, g, b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palette_overrides_are_local_and_follow_system_in_descendants() {
        let base = StyleRule::default();
        let mut root = ui_bytecode::Style::default();
        root.property(base, "theme", [0, 0, 0, 0]).unwrap();
        let root = Style::from(root);
        let light = root.resolve(None, 0, 500.0, false);
        let dark = root.resolve(None, 0, 500.0, true);

        let mut button = ui_bytecode::Style::default();
        let focus = base
            .and("focus_visible", 0)
            .unwrap()
            .and("min_width", 400)
            .unwrap();
        button.token(focus, "accent", 0xaa1122).unwrap();
        button.color_token(base, "background", "accent").unwrap();
        let button = Style::from(button);
        let on = button.resolve(Some(&dark), StyleRule::FOCUS_VISIBLE, 500.0, true);
        let narrow = button.resolve(Some(&dark), StyleRule::FOCUS_VISIBLE, 300.0, true);
        let pointer = button.resolve(Some(&dark), StyleRule::FOCUS, 500.0, true);
        assert_eq!(on.bg, Some(rgb(0xaa1122)));
        assert_eq!(narrow.bg, dark.palette.color("accent"));
        assert_eq!(pointer.bg, narrow.bg);
        assert_ne!(button.resolve(Some(&light), 0, 500.0, false).bg, narrow.bg);
    }
}
