use std::{
    borrow::Cow,
    cell::RefCell,
    collections::HashMap,
    hash::{Hash, Hasher},
    rc::{Rc, Weak},
    sync::Arc,
};

use anyhow::{Context, Result, bail, ensure};
use glui_bytecode::{
    ClipRef, KeyValueSpec, KeyframeClip, MotionProperty, OriginSpec, PlaybackSpec, RevealAxisSpec,
    StyleField, StyleRule, StyleValue, TimingSpec, TransitionSetting, Utility,
};
use glui_vm::{SequenceWeak, Value};
use peniko::Color;

use super::{
    FastMap, FrameProfile, IdHasher, Stage,
    budget::{Budget, MAX_BYTES},
    paint::{BoxShape, CornerShape},
};

#[derive(Clone, PartialEq, Eq)]
pub struct Style(Rc<InternedStyle>);

#[derive(PartialEq, Eq)]
struct InternedStyle {
    raw: glui_bytecode::Style,
    text_bytes: usize,
    state_mask: u8,
    responsive: bool,
}

#[derive(Default)]
struct Styles {
    buckets: FastMap<u64, Vec<Weak<InternedStyle>>>,
    misses: u8,
}

// Insertion work depends on the declarations already present. Key stacked
// layers by their interned prefix too, retaining it to prevent address reuse.
type DecodeKey = ((usize, u32), *const InternedStyle);

struct Decoded {
    list: SequenceWeak,
    base: Option<Style>,
    style: Style,
    work: usize,
    bytes: usize,
}

#[derive(Default)]
struct DecodedStyles {
    entries: FastMap<DecodeKey, Decoded>,
    bytes: usize,
}

impl Decoded {
    fn size(&self) -> usize {
        let size = |style: &Style| {
            style.0.raw.declarations.capacity() * size_of::<glui_bytecode::Declaration>()
                + style.text_bytes()
        };
        size(&self.style) + self.base.as_ref().map_or(0, size)
    }
}

const DECODE_LIMIT: usize = 4096;

impl DecodedStyles {
    fn insert(&mut self, key: DecodeKey, entry: Decoded) {
        let bytes = entry.size();
        if bytes > MAX_BYTES {
            return;
        }
        if self.entries.len() == DECODE_LIMIT || self.bytes + bytes > MAX_BYTES {
            self.entries.retain(|_, item| {
                if item.list.is_alive() {
                    return true;
                }
                self.bytes -= item.size();
                false
            });
            if self.entries.len() == DECODE_LIMIT || self.bytes + bytes > MAX_BYTES {
                self.entries.clear();
                self.bytes = 0;
            }
        }
        self.bytes += bytes;
        self.entries.insert(key, entry);
    }
}

thread_local! {
    static STYLES: RefCell<Styles> = RefCell::default();
    static DECODED_STYLES: RefCell<DecodedStyles> = RefCell::default();
    static SCRATCH: RefCell<glui_bytecode::Style> = RefCell::default();
    static EMPTY: Style = Style::from(glui_bytecode::Style::default());
}

fn intern(raw: Cow<'_, glui_bytecode::Style>, profile: &FrameProfile) -> Style {
    let mut hasher = IdHasher::default();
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
            profile.count(|c| c.styles_intern_hits += 1);
            if let Cow::Owned(mut scratch) = raw {
                scratch.declarations.clear();
                SCRATCH.set(scratch);
            }
            return Style(item);
        }
        let mut state_mask = 0;
        let mut responsive = false;
        for declaration in &raw.declarations {
            let rule = declaration.rule;
            state_mask |= rule.states;
            responsive |= rule.min_width != 0 || rule.max_width.is_some();
        }
        let item = Rc::new(InternedStyle {
            text_bytes: retained_text_bytes(&raw),
            state_mask,
            responsive,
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

impl From<glui_bytecode::Style> for Style {
    fn from(raw: glui_bytecode::Style) -> Self {
        intern(Cow::Owned(raw), &FrameProfile::default())
    }
}

impl From<&glui_bytecode::Style> for Style {
    fn from(raw: &glui_bytecode::Style) -> Self {
        intern(Cow::Borrowed(raw), &FrameProfile::default())
    }
}

// After verification, replace package-local indices before any layer reaches
// the thread-local interner. Shared references compare and hash by content.
pub(super) fn link_keyframes(template: &mut glui_bytecode::Template) {
    if template.keyframes.is_empty() {
        return;
    }
    let clips: Vec<_> = std::mem::take(&mut template.keyframes)
        .into_iter()
        .map(Arc::new)
        .collect();
    for declaration in template
        .styles
        .iter_mut()
        .flat_map(|style| &mut style.declarations)
    {
        if let StyleValue::Animation(reference, _) = &mut declaration.value
            && let ClipRef::Static(index) = reference
        {
            *reference = ClipRef::Shared(Arc::clone(&clips[*index as usize]));
        }
    }
}

pub fn retained_text_bytes(style: &glui_bytecode::Style) -> usize {
    style
        .declarations
        .iter()
        .map(|declaration| match &declaration.value {
            StyleValue::Token(name, _)
            | StyleValue::TokenRgba(name, _)
            | StyleValue::Tint(_, name, ..)
            | StyleValue::ColorToken(_, name) => name.len(),
            StyleValue::EnterFrom(v, _) | StyleValue::ExitTo(v, _) => v.text_bytes(),
            StyleValue::Animation(ClipRef::Shared(clip), _) => clip
                .initial
                .iter()
                .chain(clip.steps.iter().flat_map(|step| &step.values))
                .map(KeyValueSpec::text_bytes)
                .sum(),
            StyleValue::Animation(ClipRef::Static(_), _) => unreachable!("unlinked clip"),
            StyleValue::TransformOrigin(_)
            | StyleValue::Flip(_)
            | StyleValue::Reveal(..)
            | StyleValue::Collapse(..)
            | StyleValue::Number(..)
            | StyleValue::Layer(..)
            | StyleValue::Corners(_)
            | StyleValue::Transition(..)
            | StyleValue::TransitionDelay(..) => 0,
        })
        .sum()
}

pub enum StyleLayer<'a> {
    Static(&'a glui_bytecode::Style),
    Dynamic(&'a Value),
}

// Transient row lists normally die before the next row. Merge directly into
// reusable storage rather than caching their identities and interning prefixes.
pub fn apply_row_styles<'a>(
    base: &glui_bytecode::Style,
    outer: impl Iterator<Item = StyleLayer<'a>>,
    budget: &mut Budget,
) -> Result<Style> {
    let _decode = budget.profile.enter(Stage::StyleDecode);
    let previous = budget.bytes();
    budget.charge_style_work(base.declarations.len())?;
    budget.charge_bytes(retained_text_bytes(base))?;
    let mut scratch = SCRATCH.take();
    scratch.declarations.clone_from(&base.declarations);
    for layer in outer {
        merge(&mut scratch, layer, budget)?;
    }
    let style = intern(Cow::Owned(scratch), &budget.profile);
    budget.replace_bytes(budget.bytes() - previous, style.text_bytes())?;
    Ok(style)
}

pub fn apply_styles<'a>(
    layers: impl IntoIterator<Item = StyleLayer<'a>>,
    budget: &mut Budget,
) -> Result<Style> {
    let _decode = budget.profile.enter(Stage::StyleDecode);
    let mut layers = layers.into_iter();
    let previous = budget.bytes();
    let Some(first) = layers.next() else {
        return Ok(EMPTY.with(Clone::clone));
    };
    let mut style = apply_layer(None, first, budget)?;
    while let Some(layer) = layers.next() {
        // Avoid repeatedly cloning a large prefix for each outer modifier.
        if style.0.raw.declarations.len() > 64 || style.text_bytes() > 1024 {
            let mut raw = style.0.raw.clone();
            for layer in std::iter::once(layer).chain(layers) {
                merge(&mut raw, layer, budget)?;
            }
            style = intern(Cow::Owned(raw), &budget.profile);
            break;
        }
        style = apply_layer(Some(style), layer, budget)?;
    }
    // Repeated declarations were charged before copying; only the final ones
    // remain part of the scene.
    budget.replace_bytes(budget.bytes() - previous, style.text_bytes())?;
    Ok(style)
}

fn apply_layer(base: Option<Style>, layer: StyleLayer<'_>, budget: &mut Budget) -> Result<Style> {
    let list = match layer {
        StyleLayer::Static(raw) if base.is_none() => {
            budget.charge_style_work(raw.declarations.len())?;
            budget.charge_bytes(retained_text_bytes(raw))?;
            return Ok(intern(Cow::Borrowed(raw), &budget.profile));
        }
        StyleLayer::Dynamic(Value::List(seq)) => {
            let prefix = base.as_ref().map_or(std::ptr::null(), |s| Rc::as_ptr(&s.0));
            let key = (seq.cache_key(), prefix);
            let hit = DECODED_STYLES.with_borrow(|cache| {
                let entry = cache.entries.get(&key)?;
                // Replay the original decoder near a limit so interleaved
                // work and byte failures occur in exactly the original order.
                (entry.list.matches(seq)
                    && entry.work <= budget.remaining_style_work()
                    && entry.bytes <= MAX_BYTES - budget.bytes())
                .then(|| (entry.style.clone(), entry.work, entry.bytes))
            });
            if let Some((style, work, bytes)) = hit {
                budget.charge_style_work(work)?;
                budget.charge_bytes(bytes)?;
                budget.profile.count(|c| c.styles_intern_hits += 1);
                return Ok(style);
            }
            Some((seq, key))
        }
        _ => None,
    };

    let bytes = budget.bytes();
    let work = budget.remaining_style_work();
    let mut scratch = SCRATCH.take();
    if let Some(base) = &base {
        scratch.declarations.clone_from(&base.0.raw.declarations);
    }
    merge(&mut scratch, layer, budget)?;
    let style = intern(Cow::Owned(scratch), &budget.profile);
    if let Some((seq, key)) = list {
        DECODED_STYLES.with_borrow_mut(|cache| {
            cache.insert(
                key,
                Decoded {
                    list: seq.downgrade(),
                    base,
                    style: style.clone(),
                    work: work - budget.remaining_style_work(),
                    // Includes overwritten token names until the whole cascade ends.
                    bytes: budget.bytes() - bytes,
                },
            );
        });
    }
    Ok(style)
}

fn merge(
    style: &mut glui_bytecode::Style,
    layer: StyleLayer<'_>,
    budget: &mut Budget,
) -> Result<()> {
    match layer {
        StyleLayer::Static(raw) => {
            budget.charge_style_work(raw.declarations.len())?;
            budget.charge_bytes(retained_text_bytes(raw))?;
            for declaration in &raw.declarations {
                budget.charge_style_work(style.declarations.len())?;
                style.push(declaration.rule, declaration.value.clone());
            }
            Ok(())
        }
        StyleLayer::Dynamic(value) => apply(style, value, StyleRule::default(), 0, budget),
    }
}

fn apply(
    style: &mut glui_bytecode::Style,
    value: &Value,
    rule: StyleRule,
    depth: usize,
    budget: &mut Budget,
) -> Result<()> {
    ensure!(
        depth < glui_bytecode::abi::STYLE_DEPTH_LIMIT,
        "style rule nesting exceeds 128 levels"
    );
    for attr in value.list_iter()? {
        budget.charge_style_work(1)?;
        let Value::Variant(v) = attr else {
            bail!("expected a style utility")
        };
        let utility =
            Utility::decode(v.tag, v.fields.len()).context("invalid style utility or arity")?;
        budget.profile.count(|c| c.styles_decoded += 1);
        let f = &v.fields;
        let error = anyhow::Error::msg;
        if !matches!(
            utility,
            Utility::Hover
                | Utility::Rule
                | Utility::Transitions
                | Utility::TransitionDelay
                | Utility::TransformOrigin
                | Utility::EnterFrom
                | Utility::ExitTo
                | Utility::Animate
                | Utility::Flip
                | Utility::Reveal
                | Utility::Collapse
        ) {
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
            Utility::TransformOrigin
            | Utility::EnterFrom
            | Utility::ExitTo
            | Utility::Animate
            | Utility::Flip
            | Utility::Reveal
            | Utility::Collapse => {
                style
                    .push_motion(rule, utility, f, |work, bytes| {
                        budget
                            .charge_style_work(work)
                            .map_err(|_| "scene style work limit exceeded")?;
                        if bytes != 0 {
                            budget
                                .charge_bytes(bytes)
                                .map_err(|_| "scene text and attribute byte limit exceeded")?;
                        }
                        Ok(())
                    })
                    .map_err(error)?;
            }
            Utility::Transitions | Utility::TransitionDelay => {
                let setting = TransitionSetting::decode(utility, &f[1]).map_err(error)?;
                for property in f[0].list_iter()? {
                    budget.charge_style_work(1 + style.declarations.len())?;
                    style
                        .push_transition(rule, property, setting)
                        .map_err(error)?;
                }
            }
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
            Utility::TokenRgba => {
                let name = f[0].text()?;
                charge_token_name(budget, name)?;
                style.token_rgba(rule, name, f[1].int()?).map_err(error)?;
            }
            Utility::ColorToken | Utility::Tint => {
                let role = f[0].text()?;
                let name = f[1].text()?;
                for _ in 0..if matches!(role, "border" | "inner_border") {
                    4
                } else {
                    1
                } {
                    charge_token_name(budget, name)?;
                }
                if matches!(utility, Utility::Tint) {
                    style
                        .tint(rule, role, name, f[2].int()?, f[3].int()?, f[4].int()?)
                        .map_err(error)?;
                } else {
                    style.color_token(rule, role, name).map_err(error)?;
                }
            }
            Utility::Outset | Utility::Contact | Utility::InsetShadow => {
                style
                    .shadow_layer(
                        rule,
                        utility,
                        [f[0].int()?, f[1].int()?, f[2].int()?, f[3].int()?],
                        f[4].int()?,
                    )
                    .map_err(error)?;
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
pub enum Dimension {
    #[default]
    Auto,
    Px(f32),
    Percent(f32),
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum TextAlign {
    Start,
    Left,
    #[default]
    Center,
    Right,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum TextWrap {
    #[default]
    Auto,
    NoWrap,
    Wrap,
    Truncate,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Overflow {
    #[default]
    Visible,
    Clip,
    Scroll,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Edges {
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub left: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextStyle {
    pub font: Option<usize>,
    pub locale: Option<parley::Language>,
    pub base_direction: parley::BaseDirection,
    pub size: f32,
    pub weight: f32,
    pub italic: bool,
    pub tabular_nums: bool,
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
            italic: false,
            tabular_nums: false,
            tracking: 0.0,
            line_height: None,
            align: TextAlign::Center,
            wrap: TextWrap::Auto,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShadowLayer {
    pub offset: kurbo::Vec2,
    pub blur: f64,
    pub spread: f64,
    pub color: Color,
    pub inset: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FocusRing {
    pub width: f64,
    pub offset: f64,
    pub inset: bool,
    pub color: Color,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct InnerBorder {
    pub widths: [f32; 4],
    pub colors: [Option<Color>; 4],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ResolvedKeyValue {
    Scalar(f32),
    Translation(f32, f32),
    Inline(f32),
    TranslationPercent(f32, f32),
    InlinePercent(f32),
    Color(Color),
}

impl ResolvedKeyValue {
    pub fn resolve(value: &KeyValueSpec, style: &Resolved) -> Option<Self> {
        use KeyValueSpec::*;
        Some(match value {
            Opacity(v) => Self::Scalar(f32::from(*v) / 100.),
            Scale(v) => Self::Scalar(f32::from(*v) / 100.),
            Rotate(v) => Self::Scalar(f32::from(*v)),
            Translate(x, y) => Self::Translation(f32::from(*x), f32::from(*y)),
            TranslateInline(x) => Self::Inline(f32::from(if style.rtl { -*x } else { *x })),
            TranslatePercent(x, y) => Self::TranslationPercent(f32::from(*x), f32::from(*y)),
            TranslateInlinePercent(x) => {
                Self::InlinePercent(f32::from(if style.rtl { -*x } else { *x }))
            }
            BgRgba(v) | TextRgba(v) | BorderRgba(v) | InnerBorderRgba(v) => Self::Color(rgba(*v)),
            BgToken(name) | TextToken(name) | BorderToken(name) | InnerBorderToken(name) => {
                Self::Color(style.palette.color(name)?)
            }
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ResolvedMotion {
    pub timings: [Option<TimingSpec>; MotionProperty::COUNT],
    pub delays: [u32; MotionProperty::COUNT],
    pub transform_origin: OriginSpec,
    pub enter_from: [Option<(ResolvedKeyValue, TimingSpec)>; MotionProperty::COUNT],
    pub exit_to: [Option<(ResolvedKeyValue, TimingSpec)>; MotionProperty::COUNT],
    pub animation: Option<(Arc<KeyframeClip>, PlaybackSpec)>,
    pub flip: Option<TimingSpec>,
    pub reveal: Option<(bool, RevealAxisSpec, TimingSpec)>,
    pub collapse: Option<(bool, TimingSpec)>,
}

impl FocusRing {
    fn new(width: i32, offset: i32, color: Color) -> Option<Self> {
        (width > 0).then_some(Self {
            width: width.into(),
            offset: offset.max(0).into(),
            inset: offset < 0,
            color,
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Resolved {
    pub rtl: bool,
    pub high_contrast: bool,
    pub bg: Option<Color>,
    pub ink: Option<Color>,
    pub local_ink: bool,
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
    pub radius: [f32; 4],
    pub corner_shape: CornerShape,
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
    pub border: [f32; 4],
    pub border_colors: [Option<Color>; 4],
    pub inner_border: Option<Box<InnerBorder>>,
    pub shadows: Vec<ShadowLayer>,
    pub ring: Option<FocusRing>,
    pub gradient: Option<(Color, Color, i32)>,
    pub gradient_end_surface: Option<Color>,
    pub translate: (f32, f32),
    pub translate_inline: f32,
    pub translate_percent: (f32, f32),
    pub translate_inline_percent: f32,
    pub motion: Option<Box<ResolvedMotion>>,
    pub rotate: f32,
    pub scale: Option<f32>,
    pub active_rule: bool,
    pub focus_rule: bool,
    pub palette: Palette,
    surface: Option<Color>,
    pub canvas: Option<Color>,
}

// Only the fields copied by resolve. The scene and already visited parents
// stay live throughout the preorder pass, so palette pointers are stable.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct InheritedKey {
    overrides: usize,
    dark: bool,
    surface: Option<[u32; 4]>,
    ink: Option<[u32; 4]>,
    rtl: bool,
    high_contrast: bool,
    font: Option<usize>,
    locale: Option<parley::Language>,
    direction: u8,
    size: u32,
    weight: u32,
    italic: bool,
    tabular_nums: bool,
    tracking: u32,
    line_height: Option<u32>,
}

impl Resolved {
    pub fn origin(&self) -> OriginSpec {
        self.motion
            .as_ref()
            .map_or(OriginSpec::default(), |m| m.transform_origin)
    }

    pub fn reveal(&self) -> Option<(bool, RevealAxisSpec, TimingSpec)> {
        self.motion.as_ref()?.reveal
    }

    pub fn collapse(&self) -> Option<(bool, TimingSpec)> {
        self.motion.as_ref()?.collapse
    }

    pub fn flip(&self) -> Option<TimingSpec> {
        self.motion.as_ref()?.flip
    }

    pub fn timing(&self, property: MotionProperty) -> Option<TimingSpec> {
        self.motion.as_ref()?.timings[property.index()]
    }

    pub fn delay_ms(&self, property: MotionProperty) -> u32 {
        self.motion
            .as_ref()
            .map_or(0, |m| m.delays[property.index()])
    }

    pub fn shared(self) -> (Rc<Self>, InheritedKey) {
        let key = self.inherited_key();
        (Rc::new(self), key)
    }

    // Inspector output is also a JSON input to the Gleam debugger. Do not
    // serialize a copy of the inherited palette or font internals per node.
    pub fn describe(&self) -> String {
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
        if self.border != [0.0; 4] {
            let _ = write!(
                out,
                "  border {:?}px {:08x?}",
                self.border,
                self.border_colors
                    .map(|c| color(c.unwrap_or(Color::TRANSPARENT)))
            );
        }
        if let Some(inner) = self.inner_border.as_deref()
            && inner.widths != [0.0; 4]
        {
            let _ = write!(
                out,
                "  inner_border {:?}px {:08x?}",
                inner.widths,
                inner.colors.map(|c| color(c.unwrap_or(Color::TRANSPARENT)))
            );
        }
        if self.radius != [0.0; 4] {
            let _ = write!(out, "  radius {:?}", self.radius);
        }
        if self.corner_shape == CornerShape::Continuous {
            out.push_str("  continuous corners");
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
        if self.translate_percent != (0., 0.) {
            let _ = write!(out, "  translate_percent {:?}", self.translate_percent);
        }
        if self.translate_inline_percent != 0. {
            let _ = write!(
                out,
                "  translate_inline_percent {}",
                self.translate_inline_percent
            );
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

    fn snap_border_px(widths: [f32; 4], scale: f32) -> [f32; 4] {
        widths.map(|w| {
            if w == 0.0 {
                0.0
            } else if w < 0.0 {
                1.0
            } else {
                // Match Chromium/CSS device-pixel border snapping: integer
                // physical pixels so 1px borders stay crisp at fractional DPI
                // without shrinking inner boxes below their logical budget.
                (w * scale).floor().max(1.0)
            }
        })
    }

    pub fn border_px(&self, scale: f32) -> [f32; 4] {
        Self::snap_border_px(self.border, scale)
    }

    pub fn has_inner_border(&self) -> bool {
        self.inner_border
            .as_ref()
            .is_some_and(|b| b.widths != [0.0; 4])
    }

    pub fn inner_border_widths(&self) -> [f32; 4] {
        self.inner_border.as_ref().map_or([0.0; 4], |b| b.widths)
    }

    pub fn inner_border_px(&self, scale: f32) -> [f32; 4] {
        Self::snap_border_px(self.inner_border_widths(), scale)
    }

    pub fn inner_border_colors(&self) -> [Option<Color>; 4] {
        self.inner_border.as_ref().map_or([None; 4], |b| b.colors)
    }

    pub fn box_shape(&self, rect: kurbo::Rect, scale: f64) -> BoxShape {
        BoxShape::new(rect.to_rounded_rect(self.radii(scale)), self.corner_shape)
    }

    pub fn radii(&self, scale: f64) -> kurbo::RoundedRectRadii {
        let [tl, tr, br, bl] = self.radius.map(|v| f64::from(v) * scale);
        kurbo::RoundedRectRadii::new(tl, tr, br, bl)
    }

    pub fn surface(&self) -> Color {
        self.surface.unwrap_or(Color::WHITE)
    }

    fn inherited_key(&self) -> InheritedKey {
        let bits = |color: Color| color.components.map(f32::to_bits);
        InheritedKey {
            overrides: self
                .palette
                .overrides
                .as_ref()
                .map_or(0, |p| Rc::as_ptr(p) as usize),
            dark: self.palette.dark,
            surface: self.surface.map(bits),
            ink: self.ink.map(bits),
            rtl: self.rtl,
            high_contrast: self.high_contrast,
            font: self.text.font,
            locale: self.text.locale,
            direction: self.text.base_direction as u8,
            size: self.text.size.to_bits(),
            weight: self.text.weight.to_bits(),
            italic: self.text.italic,
            tabular_nums: self.text.tabular_nums,
            tracking: self.text.tracking.to_bits(),
            line_height: self.text.line_height.map(f32::to_bits),
        }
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
pub struct Palette {
    dark: bool,
    overrides: Option<Rc<HashMap<String, Color>>>,
}

impl Palette {
    pub fn color(&self, name: &str) -> Option<Color> {
        if let Some(color) = self.overrides.as_ref().and_then(|tokens| tokens.get(name)) {
            return Some(*color);
        }
        let (light, dark) = match name {
            "surface" => (0xf6f6f3, 0x151817),
            "panel" => (0xffffff, 0x202422),
            "elevated" => (0xffffff, 0x2b302e),
            "sunken" => (0xeceeea, 0x101311),
            "scrim" => return Some(rgba(if self.dark { 0x030605a6 } else { 0x0c151266 })),
            "border_subtle" => return Some(rgba(if self.dark { 0xffffff1c } else { 0x10231b18 })),
            "border" => return Some(rgba(if self.dark { 0xffffff30 } else { 0x10231b2b })),
            "border_input" => return Some(rgba(if self.dark { 0xffffff4d } else { 0x10231b4a })),
            "border_strong" => (0x778780, 0x95a29c),
            "hover" => (0xecf0ed, 0x333936),
            "selected_surface" => (0xdfeee7, 0x25483f),
            "selected_ink" => (0x154f40, 0xbef2de),
            "disabled_ink" => (0x79847e, 0x929b96),
            "focus_ring" => (0x007662, 0x88e6ca),
            "thumb" => (0xffffff, 0xffffff),
            "info_surface" => (0xe6f0fb, 0x203b51),
            "info_ink" => (0x214f80, 0xb3dcff),
            "text" => (0x192a24, 0xeff3ef),
            "muted" => (0x53645d, 0xb0bdb6),
            "accent" => (0x235f50, 0x83d5c2),
            "on_accent" => (0xffffff, 0x152c25),
            "danger" => (0x9e322d, 0xffb1aa),
            "selection" => (0xa6d9ce, 0x3f7066),
            "subtle" => (0xf1f3ef, 0x1b1f1d),
            "disabled" => (0xe6eae6, 0x303532),
            "accent_hover" => (0x194b41, 0xa0e6d5),
            "accent_pressed" => (0x153e36, 0xb9f1e3),
            "control_pressed" => (0xdfe5e1, 0x404944),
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
    pub fn identity(&self) -> usize {
        Rc::as_ptr(&self.0) as usize
    }

    pub fn responsive(&self) -> bool {
        self.0.responsive
    }

    pub fn text_bytes(&self) -> usize {
        self.0.text_bytes
    }

    /// Active pseudo-state mask and the inclusive interval where every width
    /// predicate stays unchanged. None covers all widths.
    pub fn viewport_rules(&self, width: f64) -> (u8, Option<std::ops::RangeInclusive<f64>>) {
        if !self.0.responsive {
            return (self.0.state_mask, None);
        }
        let (mut low, mut high) = (0.0_f64, f64::INFINITY);
        let mut mask = 0;
        for declaration in &self.0.raw.declarations {
            let rule = declaration.rule;
            let min = f64::from(rule.min_width);
            let max = rule.max_width.map_or(f64::INFINITY, f64::from);
            // Logical widths can be fractional at non-unit DPI. The first
            // value outside an inclusive bound is not a whole pixel away.
            if min > max {
                continue;
            } else if width < min {
                high = high.min(min.next_down());
            } else if width > max {
                low = low.max(max.next_up());
            } else {
                low = low.max(min);
                high = high.min(max);
                mask |= rule.states;
            }
        }
        (mask, Some(low..=high))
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
        // Token definitions sort first. Resolve theme before any token reads,
        // including reads on the same node as the theme declaration.
        let declarations = &self.0.raw.declarations;
        let start = declarations.partition_point(|d| d.value.field() < Some(Theme));
        let theme = declarations[start..]
            .iter()
            .take_while(|d| d.value.field() == Some(Theme))
            .filter(|d| d.rule.matches(states, width))
            .last();
        if let Some(glui_bytecode::Declaration {
            value: StyleValue::Number(_, [mode, ..]),
            ..
        }) = theme
        {
            result.palette.dark = match mode {
                1 => false,
                2 => true,
                _ => system_dark,
            };
        }

        // A later selected style can win the property without opting into fallback tint.
        result.active_rule = states & StyleRule::ACTIVE != 0
            && declarations
                .iter()
                .any(|d| d.rule.states & StyleRule::ACTIVE != 0 && d.rule.matches(states, width));
        for group in declarations.chunk_by(|a, b| a.value.cmp_key(&b.value).is_eq()) {
            // Base comes first, then conditional rules in author order.
            let Some(winner) = group.iter().rfind(|d| d.rule.matches(states, width)) else {
                continue;
            };
            result.focus_rule |= winner.rule.states & (StyleRule::FOCUS | StyleRule::FOCUS_VISIBLE)
                != 0
                && matches!(
                    winner.value.field(),
                    Some(
                        Border
                            | Background
                            | Gradient
                            | Ring
                            | TopColor
                            | RightColor
                            | BottomColor
                            | LeftColor
                            | BorderTop
                            | BorderRight
                            | BorderBottom
                            | BorderLeft
                            | InnerTopColor
                            | InnerRightColor
                            | InnerBottomColor
                            | InnerLeftColor
                            | InnerBorderTop
                            | InnerBorderRight
                            | InnerBorderBottom
                            | InnerBorderLeft
                    )
                );
            let (field, [a, b, c, d]) = match &winner.value {
                StyleValue::Number(field, args) => (*field, *args),
                StyleValue::TransformOrigin(origin) => {
                    result
                        .motion
                        .get_or_insert_with(Default::default)
                        .transform_origin = *origin;
                    continue;
                }
                StyleValue::EnterFrom(v, timing) | StyleValue::ExitTo(v, timing) => {
                    if let Some(value) = ResolvedKeyValue::resolve(v, &result) {
                        let motion = result.motion.get_or_insert_with(Default::default);
                        let stops = if matches!(winner.value, StyleValue::EnterFrom(..)) {
                            &mut motion.enter_from
                        } else {
                            &mut motion.exit_to
                        };
                        stops[v.property().index()] = Some((value, *timing));
                    }
                    continue;
                }
                StyleValue::Reveal(open, axis, timing) => {
                    result.motion.get_or_insert_with(Default::default).reveal =
                        Some((*open, *axis, *timing));
                    continue;
                }
                StyleValue::Collapse(open, timing) => {
                    result.motion.get_or_insert_with(Default::default).collapse =
                        Some((*open, *timing));
                    continue;
                }
                StyleValue::Flip(timing) => {
                    result.motion.get_or_insert_with(Default::default).flip = Some(*timing);
                    continue;
                }
                StyleValue::Animation(ClipRef::Shared(clip), mode) => {
                    result.motion.get_or_insert_with(Default::default).animation =
                        Some((Arc::clone(clip), *mode));
                    continue;
                }
                StyleValue::Animation(ClipRef::Static(_), _) => unreachable!("unlinked clip"),
                StyleValue::Transition(property, timing) => {
                    result.motion.get_or_insert_with(Default::default).timings[property.index()] =
                        Some(*timing);
                    continue;
                }
                StyleValue::TransitionDelay(property, ms) => {
                    result.motion.get_or_insert_with(Default::default).delays[property.index()] =
                        *ms;
                    continue;
                }
                StyleValue::Token(name, color) | StyleValue::TokenRgba(name, color) => {
                    let color = if matches!(winner.value, StyleValue::Token(..)) {
                        rgb(*color)
                    } else {
                        rgba(*color)
                    };
                    let overrides = result.palette.overrides.get_or_insert_with(Rc::default);
                    if overrides.get(name) != Some(&color) {
                        Rc::make_mut(overrides).insert(name.clone(), color);
                    }
                    continue;
                }
                StyleValue::ColorToken(field, name) | StyleValue::Tint(field, name, ..) => {
                    let Some(mut color) = result.palette.color(name) else {
                        continue;
                    };
                    if let StyleValue::Tint(_, _, pct, width, offset) = winner.value {
                        color.components[3] *= f32::from(pct) / 100.0;
                        if *field == Ring {
                            result.ring = FocusRing::new(width.into(), offset.into(), color);
                        }
                    }
                    match field {
                        Background => result.bg = Some(color),
                        TextColor => {
                            result.local_ink = true;
                            result.ink = Some(color);
                        }
                        TopColor | RightColor | BottomColor | LeftColor => {
                            result.border_colors[*field as usize - TopColor as usize] = Some(color);
                        }
                        InnerTopColor | InnerRightColor | InnerBottomColor | InnerLeftColor => {
                            result.inner_border.get_or_insert_default().colors
                                [*field as usize - InnerTopColor as usize] = Some(color);
                        }
                        _ => (),
                    }
                    continue;
                }
                StyleValue::Corners(radii) => {
                    result.radius = radii.map(f32::from);
                    continue;
                }
                StyleValue::Layer(field, args, packed) => {
                    let [x, y, blur, spread] = args.map(f64::from);
                    result.shadows.push(ShadowLayer {
                        offset: kurbo::Vec2::new(x, y),
                        blur,
                        spread,
                        color: rgba(*packed),
                        inset: *field == InnerShadow,
                    });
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
                Background | TextColor => {
                    let color = if b == 1 {
                        rgba(a as u32)
                    } else {
                        rgb(a as u32)
                    };
                    if field == Background {
                        result.bg = Some(color);
                    } else {
                        result.local_ink = true;
                        result.ink = Some(color);
                    }
                }
                Italic => result.text.italic = a != 0,
                TabularNums => result.text.tabular_nums = a != 0,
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
                Radius => result.radius = [n; 4],
                CornerShape => {
                    result.corner_shape = match a {
                        1 => self::CornerShape::Continuous,
                        _ => self::CornerShape::Round,
                    }
                }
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
                Border => {
                    result.border = [n; 4];
                    result.border_colors = [Some(rgb(b as u32)); 4];
                }
                BorderTop | BorderRight | BorderBottom | BorderLeft => {
                    result.border[field as usize - BorderTop as usize] = n;
                }
                TopColor | RightColor | BottomColor | LeftColor => {
                    result.border_colors[field as usize - TopColor as usize] = Some(rgba(a as u32));
                }
                InnerBorderTop | InnerBorderRight | InnerBorderBottom | InnerBorderLeft => {
                    result.inner_border.get_or_insert_default().widths
                        [field as usize - InnerBorderTop as usize] = n;
                }
                InnerTopColor | InnerRightColor | InnerBottomColor | InnerLeftColor => {
                    result.inner_border.get_or_insert_default().colors
                        [field as usize - InnerTopColor as usize] = Some(rgba(a as u32));
                }
                Ring => result.ring = FocusRing::new(a, b, rgba(c as u32)),
                Shadow => result.shadows.push(ShadowLayer {
                    offset: kurbo::Vec2::new(a.into(), b.into()),
                    blur: c.into(),
                    spread: 0.0,
                    color: rgb(d as u32).with_alpha(0.23),
                    inset: false,
                }),
                Contact | InnerShadow => (),
                Gradient => {
                    result.gradient = Some(if d == 1 {
                        (rgba(a as u32), rgba(b as u32), c)
                    } else {
                        (rgb(a as u32), rgb(b as u32), 0)
                    })
                }
                Translate => result.translate = (n, b as f32),
                TranslateInline => result.translate_inline = n,
                TranslatePercent => result.translate_percent = (n, b as f32),
                TranslateInlinePercent => result.translate_inline_percent = n,
                Transition | TransitionDelay | Animation | Flip | Reveal | Collapse | EnterFrom
                | ExitTo | TransformOrigin => (),
                Rotate => result.rotate = n,
                Scale => result.scale = Some(n / 100.0),
                Theme => (),
            }
        }
        let direction = if result.rtl { -1. } else { 1. };
        result.translate.0 += direction * result.translate_inline;
        result.translate_percent.0 += direction * result.translate_inline_percent;
        if theme.is_some() && parent.is_none() {
            result.canvas = result.palette.color("surface");
            result.surface = result.canvas.map(|c| composite(c, Color::WHITE));
        }
        if let Some((first, last, _)) = result.gradient {
            result.gradient_end_surface = Some(composite(last, result.surface()));
            result.surface = Some(composite(first, result.surface()));
        } else if let Some(bg) = result.bg {
            result.surface = Some(composite(bg, result.surface()));
        }
        if result
            .inner_border
            .as_ref()
            .is_some_and(|b| b.widths == [0.0; 4])
        {
            result.inner_border = None;
        }
        result
    }
}

pub fn composite(color: Color, surface: Color) -> Color {
    let alpha = color.components[3];
    if alpha == 1.0 {
        return color;
    }
    let mut out = surface;
    for i in 0..3 {
        out.components[i] += (color.components[i] - out.components[i]) * alpha;
    }
    out
}

pub fn rgba(value: u32) -> Color {
    let [r, g, b, a] = value.to_be_bytes();
    Color::from_rgba8(r, g, b, a)
}

fn rgb(value: u32) -> Color {
    let [_, r, g, b] = value.to_be_bytes();
    Color::from_rgb8(r, g, b)
}

#[cfg(test)]
mod tests {
    use super::*;

    use StyleLayer::{Dynamic, Static};

    #[test]
    fn dynamic_clip_checks_limits_and_resolves_motion_values() {
        use glui_bytecode::abi::{MotionPlaybackTag, MotionValueTag::*, OriginTag, TimingTag};
        let v = |tag, fields| Value::variant(tag, fields).unwrap();
        let list = |items| Value::sequence(items).unwrap();
        let timing = |ms| v(TimingTag::Spring as u16, vec![Value::Int(ms)]);
        let looped = v(MotionPlaybackTag::DecorativeLoop as u16, vec![]);
        let stop = |n| v(SetOpacity as u16, vec![Value::Int(n)]);
        let decode = |steps, initial| {
            let clip = v(0, vec![list(initial), list(steps)]);
            let attrs = list(vec![
                v(Utility::Animate as u16, vec![clip, looped.clone()]),
                v(Utility::Flip as u16, vec![timing(220)]),
                v(
                    Utility::EnterFrom as u16,
                    vec![
                        list(vec![v(SetTranslateInline as u16, vec![Value::Int(8)])]),
                        timing(70),
                    ],
                ),
                v(
                    Utility::ExitTo as u16,
                    vec![
                        list(vec![v(SetBgToken as u16, vec![Value::string("panel")])]),
                        timing(90),
                    ],
                ),
                v(
                    Utility::TransformOrigin as u16,
                    vec![v(
                        OriginTag::OriginPx as u16,
                        vec![Value::Int(1), Value::Int(2)],
                    )],
                ),
            ]);
            apply_styles([Dynamic(&attrs)], &mut Budget::new(0, 0).unwrap())
        };
        let step = |ms| v(0, vec![list(vec![stop(90)]), timing(ms)]);
        assert!(decode(vec![step(0)], vec![]).is_err());
        assert!(decode(vec![step(1); 129], vec![]).is_err());
        assert!(decode(vec![step(1), step(u32::MAX.into())], vec![]).is_err());
        assert!(decode(vec![step(1)], vec![stop(101)]).is_err());
        assert!(
            decode(
                vec![step(1)],
                vec![v(SetScale as u16, vec![Value::Int(1001)])]
            )
            .is_err()
        );
        let style = decode(vec![step(1); 128], vec![stop(3), stop(4)]).unwrap();
        let parent = Resolved {
            rtl: true,
            ..Default::default()
        };
        let s = style.resolve(Some(&parent), 0, 100., false);
        let m = s.motion.as_ref().unwrap();
        assert_eq!(m.transform_origin, OriginSpec::Px(1, 2));
        assert_eq!(s.flip(), Some(TimingSpec::Spring(220)));
        assert_eq!(
            m.animation.as_ref().unwrap().0.initial,
            [KeyValueSpec::Opacity(4)]
        );
        assert_eq!(
            m.enter_from[MotionProperty::Translate.index()],
            Some((ResolvedKeyValue::Inline(-8.), TimingSpec::Spring(70)))
        );
        assert_eq!(
            m.exit_to[MotionProperty::Background.index()],
            Some((
                ResolvedKeyValue::Color(s.palette.color("panel").unwrap()),
                TimingSpec::Spring(90)
            ))
        );
    }

    #[test]
    fn motion_layers_match_static_cascade_and_inherited_direction() {
        use glui_bytecode::{
            BezierSpec, EasingSpec,
            MotionProperty::*,
            abi::{EasingTag, TimingTag},
        };
        let variant = |tag, fields| Value::variant(tag, fields).unwrap();
        let list = |items| Value::sequence(items).unwrap();
        let opacity = variant(Opacity as u16, vec![]);
        let scale = variant(Scale as u16, vec![]);
        let properties = list(vec![opacity.clone(), scale]);
        let curve = variant(
            EasingTag::CubicBezier as u16,
            vec![
                Value::Float(0.25),
                Value::Float(-0.5),
                Value::Float(0.8),
                Value::Float(1.25),
            ],
        );
        let tween = variant(TimingTag::Tween as u16, vec![Value::Int(130), curve]);
        let spring = variant(TimingTag::Spring as u16, vec![Value::Int(-1)]);
        let hover = variant(
            Utility::Transitions as u16,
            vec![list(vec![opacity]), spring],
        );
        let values = list(vec![
            variant(Utility::Transitions as u16, vec![properties.clone(), tween]),
            variant(
                Utility::TransitionDelay as u16,
                vec![properties, Value::Int(40)],
            ),
            variant(Utility::Hover as u16, vec![list(vec![hover])]),
            variant(
                Utility::Property as u16,
                vec![
                    Value::string("translate_inline"),
                    Value::Int(14),
                    Value::Int(0),
                    Value::Int(0),
                    Value::Int(0),
                ],
            ),
        ]);
        let mut budget = Budget::new(0, 0).unwrap();
        let dynamic = apply_styles([Dynamic(&values)], &mut budget).unwrap();
        let mut raw = glui_bytecode::Style::default();
        let rule = StyleRule::default();
        let timing = TimingSpec::Tween(
            130,
            EasingSpec::CubicBezier(BezierSpec::new(0.25, -0.5, 0.8, 1.25).unwrap()),
        );
        for p in [Opacity, Scale] {
            raw.push(rule, StyleValue::Transition(p, timing));
            raw.push(rule, StyleValue::TransitionDelay(p, 40));
        }
        raw.push(
            rule.and("hover", 0).unwrap(),
            StyleValue::Transition(Opacity, TimingSpec::Spring(0)),
        );
        raw.property(rule, "translate_inline", [14, 0, 0, 0])
            .unwrap();
        assert_eq!(dynamic.0.raw, raw);
        let plain = dynamic.resolve(None, 0, 400., false);
        assert_eq!(plain.translate, (14., 0.));
        assert_eq!(plain.timing(Opacity), Some(timing));
        let rtl = Resolved {
            rtl: true,
            ..Default::default()
        };
        let hovered = dynamic.resolve(Some(&rtl), StyleRule::HOVER, 400., false);
        assert_eq!(hovered.translate, (-14., 0.));
        assert_eq!(hovered.timing(Opacity), Some(TimingSpec::Spring(0)));
        assert_eq!(hovered.timing(Scale), Some(timing));
        assert_eq!(hovered.delay_ms(Opacity), 40);
        assert_eq!(hovered.delay_ms(Scale), 40);
        raw.property(rule, "translate", [3, 5, 0, 0]).unwrap();
        assert_eq!(
            Style::from(raw)
                .resolve(Some(&rtl), 0, 400., false)
                .translate,
            (-11., 5.)
        );
    }

    #[test]
    fn rejects_invalid_motion_values_even_for_empty_property_lists() {
        use glui_bytecode::abi::TimingTag;
        for (kind, value) in [
            (Utility::TransitionDelay, Value::Int(-1)),
            (Utility::TransitionDelay, Value::Int(i64::MAX)),
            (
                Utility::Transitions,
                Value::variant(TimingTag::Spring as u16, vec![Value::Int(i64::MAX)]).unwrap(),
            ),
            (
                Utility::Transitions,
                Value::variant(TimingTag::Tween as u16, vec![Value::Int(20)]).unwrap(),
            ),
        ] {
            let utility =
                Value::variant(kind as u16, vec![Value::sequence(vec![]).unwrap(), value]).unwrap();
            let list = Value::sequence(vec![utility]).unwrap();
            assert!(apply_styles([Dynamic(&list)], &mut Budget::new(0, 0).unwrap()).is_err());
        }
    }

    fn token(rgb: i64) -> Value {
        Value::variant(
            Utility::Token as u16,
            vec![Value::string("accent"), Value::Int(rgb)],
        )
        .unwrap()
    }

    #[test]
    fn shared_list_reuses_style_and_charges_overwritten_tokens() {
        let list = Value::sequence(vec![token(1), token(2)]).unwrap();
        let mut budget = Budget::new(0, 0).unwrap();
        budget.profile = FrameProfile::enabled();
        let before = budget.remaining_style_work();
        let first = apply_styles([Dynamic(&list)], &mut budget).unwrap();
        let work = before - budget.remaining_style_work();
        assert_eq!(budget.profile.take().styles_decoded, 2);
        assert_eq!(budget.bytes(), 6);

        let before = budget.remaining_style_work();
        let second = apply_styles([Dynamic(&list.clone())], &mut budget).unwrap();
        assert!(Rc::ptr_eq(&first.0, &second.0));
        let counters = budget.profile.take();
        assert_eq!(counters.styles_decoded, 0);
        assert_eq!(counters.styles_intern_hits, 1);
        assert_eq!(before - budget.remaining_style_work(), work);
        assert_eq!(budget.bytes(), 12);

        for value in [list, Value::sequence(vec![token(1), token(2)]).unwrap()] {
            let mut limited = Budget::new(0, MAX_BYTES - 11).unwrap();
            let err = apply_styles([Dynamic(&value)], &mut limited).err().unwrap();
            assert_eq!(
                err.to_string(),
                "scene text and attribute byte limit exceeded"
            );
            assert_eq!(limited.bytes(), MAX_BYTES - 5);
        }
    }

    #[test]
    fn failed_layers_never_publish_partial_styles() {
        for (value, bytes, message) in [
            (Value::Int(1), 0, "expected a style utility"),
            (token(-1), 0, "Native style value is out of range."),
            (
                token(2),
                MAX_BYTES - 6,
                "scene text and attribute byte limit exceeded",
            ),
        ] {
            let list = Value::sequence(vec![token(1), value]).unwrap();
            let mut budget = Budget::new(0, bytes).unwrap();
            let err = apply_styles([Dynamic(&list)], &mut budget).err().unwrap();
            assert_eq!(err.to_string(), message);
            let Value::List(seq) = list else {
                unreachable!()
            };
            DECODED_STYLES.with_borrow(|cache| {
                assert!(!cache.entries.values().any(|entry| entry.list.matches(&seq)));
            });
        }
    }

    #[test]
    fn decoded_cache_sweeps_dead_lists_and_bounds_live_entries() {
        let mut budget = Budget::new(0, 0).unwrap();
        let mut lists = Vec::new();
        for _ in 0..DECODE_LIMIT {
            let list = Value::sequence(vec![token(1)]).unwrap();
            apply_styles([Dynamic(&list)], &mut budget).unwrap();
            lists.push(list);
        }
        let live = lists.pop().unwrap();
        drop(lists);
        let next = Value::sequence(vec![token(2)]).unwrap();
        apply_styles([Dynamic(&next)], &mut budget).unwrap();
        budget.profile = FrameProfile::enabled();
        apply_styles([Dynamic(&live)], &mut budget).unwrap();
        assert_eq!(budget.profile.take().styles_decoded, 0);
        DECODED_STYLES.with_borrow(|cache| assert_eq!(cache.entries.len(), 2));

        let mut keep = vec![live, next];
        for _ in 2..=DECODE_LIMIT {
            let list = Value::sequence(vec![token(3)]).unwrap();
            apply_styles([Dynamic(&list)], &mut budget).unwrap();
            keep.push(list);
        }
        DECODED_STYLES.with_borrow(|cache| assert!(cache.entries.len() <= DECODE_LIMIT));
        let style = apply_styles([Dynamic(&keep[0])], &mut budget).unwrap();
        assert_eq!(style.text_bytes(), 6);
    }

    #[test]
    fn stacked_styles_preserve_prefix_and_last_override() {
        let gap = |n| Value::variant(Utility::Gap as u16, vec![Value::Int(n)]).unwrap();
        let inner = Value::sequence(vec![gap(1), token(1)]).unwrap();
        let outer = Value::sequence(vec![gap(7)]).unwrap();
        let mut raw = glui_bytecode::Style::default();
        raw.token(StyleRule::default(), "accent", 2).unwrap();
        let mut budget = Budget::new(0, 0).unwrap();
        budget.profile = FrameProfile::enabled();
        for pass in 0..2 {
            let a = apply_styles([Dynamic(&inner), Dynamic(&outer)], &mut budget).unwrap();
            let b = apply_styles([Static(&raw), Dynamic(&outer)], &mut budget).unwrap();
            let c = apply_styles([Dynamic(&outer), Dynamic(&inner)], &mut budget).unwrap();
            assert_ne!(a.0.raw, b.0.raw);
            for (style, gap) in [(a, 7.0), (b, 7.0), (c, 1.0)] {
                assert_eq!(style.resolve(None, 0, 300.0, false).gap_x, gap);
            }
            assert_eq!(budget.bytes(), 18 * (pass + 1));
            let counters = budget.profile.take();
            if pass == 1 {
                assert_eq!(counters.styles_decoded, 0);
            }
        }
    }

    #[test]
    fn hover_changes_corner_shape_without_changing_or_inheriting_radii() {
        let base = StyleRule::default();
        let mut raw = glui_bytecode::Style::default();
        raw.property(base, "radius", [24, 0, 0, 0]).unwrap();
        raw.property(base, "corner_shape", [0; 4]).unwrap();
        raw.property(base.and("hover", 0).unwrap(), "corner_shape", [1, 0, 0, 0])
            .unwrap();
        let style = Style::from(raw);
        let plain = style.resolve(None, 0, 400., false);
        let hovered = style.resolve(None, StyleRule::HOVER, 400., false);
        assert_eq!(plain.corner_shape, CornerShape::Round);
        assert!(!plain.describe().contains("continuous corners"));
        assert_eq!(hovered.corner_shape, CornerShape::Continuous);
        assert!(hovered.describe().contains("continuous corners"));
        assert_eq!(plain.radius, [24.; 4]);
        assert_eq!(hovered.radius, plain.radius);

        let child = Style::from(glui_bytecode::Style::default());
        let child = child.resolve(Some(&hovered), 0, 400., false);
        assert_eq!(child.corner_shape, CornerShape::Round);
        assert_eq!(child.radius, [0.; 4]);
    }

    #[test]
    fn translucent_tokens_composite_over_inherited_surfaces() {
        let base = StyleRule::default();
        let mut root = glui_bytecode::Style::default();
        root.property(base, "theme", [0; 4]).unwrap();
        root.token_rgba(base, "wash", 0x00000080).unwrap();
        let root = Style::from(root);
        let mut raw = glui_bytecode::Style::default();
        raw.tint(base, "background", "wash", 50, -2, 0).unwrap();
        raw.property(base, "text_rgba", [0x0000ff00, 0, 0, 0])
            .unwrap();
        raw.tint(base, "border", "border_input", 100, 1, 0).unwrap();
        raw.tint(base, "border_bottom", "border", 100, -1, 0)
            .unwrap();
        raw.color_token(base.and("focus", 0).unwrap(), "border", "border_subtle")
            .unwrap();
        let style = Style::from(raw);
        for dark in [false, true] {
            let parent = root.resolve(None, 0, 500.0, dark);
            let s = style.resolve(Some(&parent), StyleRule::FOCUS, 500.0, dark);
            assert_eq!(s.ink, Some(rgba(0x0000ff00)));
            assert_eq!(s.bg, Some(rgba(0x00000040)));
            assert!(s.surface().components[0] < parent.surface().components[0]);
            assert_eq!(s.surface().components[3], 1.0);
            let border = parent.palette.color("border_subtle").unwrap();
            assert!(border.components[3] > 0.0 && border.components[3] < 1.0);
            assert_eq!(s.border_colors, [Some(border); 4]);
            assert_eq!(s.border_px(2.0), [2.0, 2.0, 1.0, 2.0]);
            assert!(s.focus_rule);
        }
    }

    #[test]
    fn palette_overrides_are_local_and_follow_system_in_descendants() {
        let base = StyleRule::default();
        let mut root = glui_bytecode::Style::default();
        root.property(base, "theme", [0, 0, 0, 0]).unwrap();
        let root = Style::from(root);
        let light = root.resolve(None, 0, 500.0, false);
        let dark = root.resolve(None, 0, 500.0, true);

        let mut button = glui_bytecode::Style::default();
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

    #[test]
    fn inner_border_supports_per_side_tokens_hairlines_focus_and_clearing() {
        let base = StyleRule::default();
        let mut raw = glui_bytecode::Style::default();
        raw.tint(base, "inner_border", "danger", 50, 1, 0).unwrap();
        raw.tint(base, "inner_border_bottom", "border", 100, -1, 0)
            .unwrap();
        raw.color_token(
            base.and("focus_visible", 0).unwrap(),
            "inner_border",
            "accent",
        )
        .unwrap();
        raw.property(base.and("hover", 0).unwrap(), "inner_border", [0, 0, 0, 0])
            .unwrap();

        let style = Style::from(raw);
        let resting = style.resolve(None, 0, 500.0, false);
        assert!(resting.has_inner_border());
        assert_eq!(resting.inner_border_px(2.0), [2.0, 2.0, 1.0, 2.0]);
        assert!(resting.describe().contains("inner_border"));
        assert!(!resting.focus_rule);
        let danger = resting.palette.color("danger").unwrap();
        assert!(
            (resting.inner_border_colors()[0].unwrap().components[3] - danger.components[3] * 0.5)
                .abs()
                < 1e-6
        );

        let focused = style.resolve(None, StyleRule::FOCUS_VISIBLE, 500.0, false);
        assert!(focused.focus_rule);
        assert_eq!(
            focused.inner_border_colors(),
            [focused.palette.color("accent"); 4]
        );

        let cleared = style.resolve(None, StyleRule::HOVER, 500.0, false);
        assert!(!cleared.has_inner_border());
        assert!(cleared.inner_border.is_none());
        assert!(!cleared.describe().contains("inner_border"));
    }
}
