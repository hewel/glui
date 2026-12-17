use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, VecDeque},
    hash::{Hash, Hasher},
    ops::Range,
    rc::Rc,
    sync::Arc,
};

use anyrender::{Glyph, PaintScene, Scene};
use kurbo::{Affine, Line, Point, Rect, RoundedRectRadii, Vec2};
use parley::{
    Affinity, Alignment, AlignmentOptions, Cursor, FontContext, FontFamily, FontFamilyName,
    FontStyle, FontWeight, Layout, LayoutContext, LineHeight, OverflowWrap, PositionedLayoutItem,
    Selection, StyleProperty,
    fontique::{Attributes, QueryFamily, QueryStatus},
    setting::{FontVariation, Tag},
};
use peniko::{Blob, Color};
use taffy::prelude::{AvailableSpace, Size};
use unicode_segmentation::UnicodeSegmentation;

use super::{BoxShape, Label, Resolved, ValueForText, contrast, list::Target};
use crate::app::style::{Dimension, TextAlign, TextStyle, TextWrap};
use crate::resources::ProjectResources;
use anyhow::{Result, bail, ensure};

#[derive(Clone, Default, PartialEq)]
pub(super) struct Span {
    range: Range<usize>,
    bold: bool,
    italic: bool,
    underline: bool,
    strike: bool,
    code: bool,
    color: Option<Color>,
}

pub fn validate_spans(text: &str, encoded: &str) -> Result<()> {
    ensure!(
        text.len() <= 65536 && encoded.len() <= 32768,
        "rich text byte limit exceeded"
    );
    decode_spans(text, encoded, None, |_| {})
}

fn decode_spans(
    text: &str,
    encoded: &str,
    style: Option<&Resolved>,
    mut emit: impl FnMut(Span),
) -> Result<()> {
    let mut records = encoded.split(';');
    ensure!(records.next() == Some("v1"), "invalid span version");
    let mut start = 0;
    for (index, record) in records.enumerate() {
        ensure!(index < 256, "span count limit exceeded");
        let mut fields = record.split(',');
        let len = fields.next().unwrap().parse::<u32>()? as usize;
        ensure!(
            len <= text.len() - start && text.is_char_boundary(start + len),
            "invalid span boundary"
        );
        let mut span = Span {
            range: start..start + len,
            ..Default::default()
        };
        let mut colored = false;
        for field in fields {
            match field {
                "b" => span.bold = true,
                "i" => span.italic = true,
                "u" => span.underline = true,
                "s" => span.strike = true,
                "m" => span.code = true,
                _ if !colored && field.starts_with('#') => {
                    span.color = Some(crate::app::style::rgba(field[1..].parse()?));
                    colored = true;
                }
                _ if !colored && field.starts_with('@') && field.len() > 1 => {
                    span.color = style.and_then(|s| s.palette.color(&field[1..]));
                    colored = true;
                }
                _ => bail!("invalid inline style"),
            }
        }
        if let Some(s) = style
            && s.high_contrast
        {
            span.color = span.color.filter(|&c| {
                let readable =
                    |surface| contrast(crate::app::style::composite(c, surface), surface) >= 7.0;
                readable(s.surface()) && s.gradient_end_surface.is_none_or(readable)
            });
        }
        if len != 0 {
            emit(span);
        }
        start += len;
    }
    ensure!(start == text.len(), "span lengths must cover text");
    Ok(())
}

pub(super) struct Shaper {
    resources: Arc<ProjectResources>,
    pub(super) profile: crate::app::FrameProfile,
    fonts: FontContext,
    pub(super) site_fonts: Vec<Blob<u8>>,
    pub(super) font_epoch: u64,
    font_generation: u64,
    ascii_families: super::FastMap<(u32, bool), Option<Box<str>>>,
    #[cfg(target_os = "linux")]
    latin_fallback_cached: bool,
    faces: HashMap<String, Option<usize>>,
    families: Vec<String>,
    context: LayoutContext<Option<Color>>,
    scratch: String,
    boundaries: Vec<usize>,
    labels: LabelCache,
}

const DEFAULT_STACK: &str = "Inter, system-ui, sans-serif";
const ASCII_FAMILY_LIMIT: usize = 64;

fn ascii_family(fonts: &mut FontContext, attrs: Attributes) -> Option<Box<str>> {
    // Fontique expands generics in collection order. Script and locale only
    // affect fallbacks, which follow all explicit and generic families.
    let mut query = fonts.collection.query(&mut fonts.source_cache);
    query.set_families(
        FontFamilyName::parse_css_list(DEFAULT_STACK).map_while(|item| {
            Some(match item.ok()? {
                FontFamilyName::Named(std::borrow::Cow::Borrowed(name)) => QueryFamily::Named(name),
                FontFamilyName::Named(_) => return None,
                FontFamilyName::Generic(generic) => QueryFamily::Generic(generic),
            })
        }),
    );
    query.set_attributes(attrs);
    let mut id = None;
    query.matches_with(|font| {
        // Stop even on failure: a later complete face could displace glyphs
        // from a subset. Space also selects Parley's first font for metrics.
        if let Some(map) = font.charmap()
            && (' '..='~')
                .all(|ch| font.in_unicode_range(ch) && map.map(ch).is_some_and(|glyph| glyph != 0))
        {
            id = Some(font.family.0);
        }
        QueryStatus::Stop
    });
    drop(query);
    let name: Box<str> = fonts.collection.family_name(id?)?.into();
    (fonts.collection.family_id(&name) == id).then_some(name)
}

const LABEL_LIMIT: usize = 8192;
const LABEL_BYTES: usize = 64 * 1024 * 1024;

#[derive(Default)]
struct LabelCache {
    entries: super::FastMap<u64, Rc<CachedLabel>>,
    fifo: VecDeque<u64>,
    bytes: usize,
}

#[derive(Clone, Copy, PartialEq)]
struct LabelStyle {
    text: TextStyle,
    ink: Option<Color>,
    max_width: Dimension,
    scale_bits: u32,
}

pub struct CachedLabel {
    value: Box<str>,
    spans: Box<[Span]>,
    style: LabelStyle,
    layout: Layout<Option<Color>>,
    min: f32,
    max: f32,
    single_line_size: Size<f32>,
    min_content_size: Cell<Option<Size<f32>>>,
    bytes: usize,
}

impl LabelCache {
    // Parley doesn't expose allocation sizes. Charge both text copies and
    // reserve space for runs, clusters, glyphs, lines and style records.
    fn charge(value: &str, spans: &[Span]) -> usize {
        size_of::<CachedLabel>()
            + 1024
            + value.len() * 514
            + spans.len() * (size_of::<Span>() + 512)
    }

    fn insert(&mut self, key: u64, entry: Rc<CachedLabel>) {
        while self.entries.len() >= LABEL_LIMIT || self.bytes + entry.bytes > LABEL_BYTES {
            let oldest = self.fifo.pop_front().unwrap();
            self.bytes -= self.entries.remove(&oldest).unwrap().bytes;
        }
        self.bytes += entry.bytes;
        self.fifo.push_back(key);
        self.entries.insert(key, entry);
    }
}

#[cfg(test)]
impl Default for Shaper {
    fn default() -> Self {
        Self::new(ProjectResources::empty())
    }
}

// A host can retain a grid across replacement painters and windows.
fn next_font_epoch() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

impl Shaper {
    pub(super) fn new(resources: Arc<ProjectResources>) -> Self {
        Self {
            font_generation: resources.font_generation(),
            resources,
            profile: Default::default(),
            fonts: FontContext::default(),
            site_fonts: Vec::new(),
            font_epoch: next_font_epoch(),
            ascii_families: Default::default(),
            #[cfg(target_os = "linux")]
            latin_fallback_cached: false,
            faces: HashMap::new(),
            families: Vec::new(),
            context: LayoutContext::default(),
            scratch: String::new(),
            boundaries: Vec::new(),
            labels: LabelCache::default(),
        }
    }

    pub(super) fn refresh_resources(&mut self) {
        let generation = self.resources.font_generation();
        // Explicit asset references may also point at extensionless font files.
        if self.font_generation != generation
            || self.faces.keys().any(|name| {
                name.strip_prefix("asset:")
                    .is_some_and(|path| !crate::resources::is_font_path(path))
            })
        {
            self.font_generation = generation;
            self.refresh_fonts();
        }
    }

    pub fn refresh_fonts(&mut self) {
        self.font_epoch = next_font_epoch();
        self.labels = LabelCache::default();
        self.ascii_families.clear();
        self.context = LayoutContext::default();
        #[cfg(target_os = "linux")]
        {
            self.latin_fallback_cached = false;
        }
        if !self.faces.is_empty() {
            // Asset aliases belong to the old collection, unlike host-provided fonts.
            self.fonts = FontContext::default();
            self.faces.clear();
            self.families.clear();
            for blob in &self.site_fonts {
                Self::install(&mut self.fonts, blob);
            }
        }
    }

    fn install(fonts: &mut FontContext, blob: &Blob<u8>) -> usize {
        let families = fonts.collection.register_fonts(blob.clone(), None);
        let count = families.len();
        fonts.collection.append_generic_families(
            parley::fontique::GenericFamily::SystemUi,
            families.into_iter().map(|(id, _)| id),
        );
        count
    }

    pub(super) fn register_fonts(&mut self, blobs: impl IntoIterator<Item = Blob<u8>>) -> usize {
        let mut count = 0;
        for blob in blobs {
            let added = Self::install(&mut self.fonts, &blob);
            if added != 0 {
                self.site_fonts.push(blob);
                count += added;
            }
        }
        if count != 0 {
            self.refresh_fonts();
        }
        count
    }

    pub fn font(&mut self, name: &str) -> Option<usize> {
        if let Some(&face) = self.faces.get(name) {
            return face;
        }
        let id = self.families.len();
        let family = if let Some(path) = name.strip_prefix("asset:") {
            self.resources.bytes(path).and_then(|bytes| {
                if bytes.len() > 16 * 1024 * 1024 {
                    return None;
                }
                // Bind to this packaged file, not an installed face that happens
                // to use the same metadata family name.
                let family = format!("Glui Asset #{id}");
                let info = parley::fontique::FontInfoOverride {
                    family_name: Some(&family),
                    ..Default::default()
                };
                let faces = self
                    .fonts
                    .collection
                    .register_fonts(Blob::new(bytes), Some(info));
                self.ascii_families.clear();
                (!faces.is_empty()).then_some(family)
            })
        } else {
            Some(name.to_owned())
        };
        let registered = family.map(|family| {
            self.families.push(family);
            id
        });
        self.faces.insert(name.to_owned(), registered);
        registered
    }

    pub(super) fn grid_families(&mut self, names: &[&str]) -> Vec<FontFamilyName<'static>> {
        use parley::GenericFamily;

        // Keep entries literal: commas and quotes in names aren't CSS delimiters.
        let mut stack = Vec::with_capacity(names.len() + 1);
        for name in names.iter().map(|s| s.trim()) {
            if name.starts_with("asset:") {
                if let Some(id) = self.font(name) {
                    stack.push(FontFamilyName::Named(self.families[id].clone().into()));
                }
            } else if let Some(generic) = GenericFamily::parse(name) {
                stack.push(FontFamilyName::Generic(generic));
            } else {
                stack.push(FontFamilyName::Named(name.to_owned().into()));
            }
        }
        let mono = FontFamilyName::Generic(GenericFamily::Monospace);
        if !stack.contains(&mono) {
            stack.push(mono);
        }
        stack
    }

    fn shape_label(
        &mut self,
        value: &str,
        resolved: &Resolved,
        scale: f32,
        spans: &[Span],
    ) -> Rc<CachedLabel> {
        let style = LabelStyle {
            text: resolved.text,
            ink: resolved.ink,
            max_width: resolved.max_width,
            scale_bits: scale.to_bits(),
        };
        // Hash only for indexing. Always compare every input on a hit;
        // a collision simply bypasses insertion rather than aliasing styles.
        let text = style.text;
        let mut hash = crate::app::IdHasher::default();
        value.as_bytes().hash(&mut hash);
        (
            text.font,
            text.size.to_bits(),
            text.weight.to_bits(),
            text.base_direction as u8,
            text.wrap as u8,
            style.scale_bits,
            style.ink.map(|c| c.components.map(f32::to_bits)),
            match style.max_width {
                Dimension::Auto => None,
                Dimension::Px(w) => Some((false, w.to_bits())),
                Dimension::Percent(w) => Some((true, w.to_bits())),
            },
            (
                text.italic,
                text.tabular_nums,
                text.tracking.to_bits(),
                text.line_height.map(f32::to_bits),
                text.align as u8,
                text.locale.as_ref().map(|l| l.as_str()),
            ),
        )
            .hash(&mut hash);
        for span in spans {
            (
                &span.range,
                span.bold,
                span.italic,
                span.underline,
                span.strike,
                span.code,
                span.color.map(|c| c.components.map(f32::to_bits)),
            )
                .hash(&mut hash);
        }
        let key = hash.finish();
        let hit = self.labels.entries.get(&key);
        if let Some(label) = hit
            && label.style == style
            && &*label.value == value
            && &*label.spans == spans
        {
            self.profile.count(|c| c.text_cache_hits += 1);
            return Rc::clone(label);
        }
        let insert = hit.is_none();
        let mut layout = Layout::default();
        self.shape(&mut layout, value, text, scale, None, spans);
        let widths = layout.calculate_content_widths();
        layout.break_all_lines(None);
        let label = Rc::new(CachedLabel {
            value: value.into(),
            spans: spans.into(),
            style,
            min: widths.min,
            max: widths.max,
            single_line_size: measured_size(&layout),
            min_content_size: Cell::new(None),
            layout,
            bytes: LabelCache::charge(value, spans),
        });
        if insert {
            self.labels.insert(key, Rc::clone(&label));
        }
        label
    }

    pub fn shape(
        &mut self,
        layout: &mut Layout<Option<Color>>,
        value: &str,
        style: TextStyle,
        scale: f32,
        underline: Option<Range<usize>>,
        spans: &[Span],
    ) {
        self.shape_with_families(layout, value, style, scale, underline, spans, &[]);
    }

    pub(super) fn shape_with_families(
        &mut self,
        layout: &mut Layout<Option<Color>>,
        value: &str,
        style: TextStyle,
        scale: f32,
        underline: Option<Range<usize>>,
        spans: &[Span],
        families: &[FontFamilyName<'_>],
    ) {
        #[cfg(target_os = "linux")]
        if style.locale.is_some() && !self.latin_fallback_cached {
            // Fontique 0.14 strips the locale from Latin fallback keys but
            // doesn't cache those lookups. The script-only key selects the
            // same family and caches it, avoiding FcFontMatch for every label.
            let _ = self
                .fonts
                .collection
                .fallback_families(parley::fontique::Script::from_bytes(*b"Latn"));
            self.latin_fallback_cached = true;
        }
        let family = if !families.is_empty() {
            FontFamily::List(families.into())
        } else if let Some(id) = style.font {
            FontFamily::from(self.families[id].as_str())
        } else if !spans.iter().any(|s| s.code || s.bold || s.italic)
            && value.bytes().all(|b| (b' '..=b'~').contains(&b))
        {
            let key = (style.weight.to_bits(), style.italic);
            if self.ascii_families.len() == ASCII_FAMILY_LIMIT
                && !self.ascii_families.contains_key(&key)
            {
                self.ascii_families.clear();
            }
            let name = self.ascii_families.entry(key).or_insert_with(|| {
                ascii_family(
                    &mut self.fonts,
                    Attributes {
                        weight: FontWeight::new(style.weight),
                        style: if style.italic {
                            FontStyle::Italic
                        } else {
                            FontStyle::Normal
                        },
                        ..Default::default()
                    },
                )
            });
            name.as_deref()
                .map_or_else(|| FontFamily::from(DEFAULT_STACK), FontFamily::named)
        } else {
            FontFamily::from(DEFAULT_STACK)
        };
        let mut builder = self
            .context
            .ranged_builder(&mut self.fonts, value, scale, true);
        builder.push_default(StyleProperty::FontFamily(family));
        if style.italic {
            builder.push_default(StyleProperty::FontStyle(FontStyle::Italic));
        }
        if style.tabular_nums {
            builder.push_default(StyleProperty::FontFeatures("'tnum' 1".into()));
        }
        if let Some(locale) = style.locale {
            builder.push_default(StyleProperty::Locale(Some(locale)));
        }
        builder.set_base_direction(style.base_direction);
        builder.push_default(StyleProperty::FontSize(style.size));
        // Match CoreText optical sizing on variable UI fonts (Inter, SF Pro, etc.).
        let opsz = [FontVariation::new(Tag::new(b"opsz"), style.size)];
        builder.push_default(StyleProperty::FontVariations(opsz.as_slice().into()));
        builder.push_default(StyleProperty::FontWeight(FontWeight::new(style.weight)));
        if style.tracking != 0.0 {
            builder.push_default(StyleProperty::LetterSpacing(style.tracking * style.size));
        }
        if let Some(height) = style.line_height {
            builder.push_default(StyleProperty::LineHeight(LineHeight::FontSizeRelative(
                height,
            )));
        }
        if matches!(style.wrap, TextWrap::Wrap) {
            builder.push_default(StyleProperty::OverflowWrap(OverflowWrap::Anywhere));
        }
        if let Some(range) = underline {
            builder.push(StyleProperty::Underline(true), range);
        }
        for span in spans {
            // Ellipsis probes only include spans starting inside the prefix.
            let range = span.range.start..value.ceil_char_boundary(span.range.end.min(value.len()));
            if span.bold {
                builder.push(StyleProperty::FontWeight(FontWeight::BOLD), range.clone());
            }
            if span.italic {
                builder.push(StyleProperty::FontStyle(FontStyle::Italic), range.clone());
            }
            if span.code {
                builder.push(
                    StyleProperty::FontFamily(FontFamily::from("monospace")),
                    range.clone(),
                );
            }
            if span.underline {
                builder.push(StyleProperty::Underline(true), range.clone());
            }
            if span.strike {
                builder.push(StyleProperty::Strikethrough(true), range.clone());
            }
            if let Some(color) = span.color {
                builder.push(StyleProperty::Brush(Some(color)), range);
            }
        }
        builder.build_into(layout, value);
        self.profile.count(|c| c.text_shaped += 1);
        layout.set_alignment(
            match style.align {
                TextAlign::Start => Alignment::Start,
                TextAlign::Left => Alignment::Left,
                TextAlign::Center => Alignment::Center,
                TextAlign::Right => Alignment::Right,
            },
            AlignmentOptions::default(),
        );
    }

    fn ellipsize(
        &mut self,
        label: &mut Layout<Option<Color>>,
        value: &str,
        style: TextStyle,
        scale: f32,
        width: f32,
        spans: &[Span],
    ) -> usize {
        self.profile.count(|c| c.text_ellipsized += 1);
        let value = value.split(['\n', '\r']).next().unwrap_or_default();
        let mut boundaries = std::mem::take(&mut self.boundaries);
        let mut scratch = std::mem::take(&mut self.scratch);
        boundaries.clear();
        boundaries.extend(value.grapheme_indices(true).map(|(idx, _)| idx));
        boundaries.push(value.len());
        let mut lo = 0;
        let mut hi = boundaries.len();
        while lo < hi {
            let at = (lo + hi) / 2;
            scratch.clear();
            scratch.push_str(&value[..boundaries[at]]);
            scratch.push('…');
            let visible = &spans[..spans.partition_point(|s| s.range.start < boundaries[at])];
            self.shape(label, &scratch, style, scale, None, visible);
            label.break_all_lines(None);
            if label.full_width() <= width {
                lo = at + 1;
            } else {
                hi = at;
            }
        }
        scratch.clear();
        let prefix = boundaries[lo.saturating_sub(1)];
        scratch.push_str(&value[..prefix]);
        scratch.push('…');
        let visible = &spans[..spans.partition_point(|s| s.range.start < prefix)];
        self.shape(label, &scratch, style, scale, None, visible);
        label.break_all_lines(None);
        self.boundaries = boundaries;
        self.scratch = scratch;
        prefix
    }
}

fn measured_size(layout: &Layout<Option<Color>>) -> Size<f32> {
    Size {
        width: layout.full_width().ceil(),
        height: layout.height().ceil(),
    }
}

#[derive(Default)]
enum TextLayout {
    #[default]
    Empty,
    Shared(Rc<CachedLabel>),
    Owned(Box<Layout<Option<Color>>>),
}

#[cfg(test)]
pub(super) const TEXT_LAYOUT_BYTES: usize = size_of::<TextLayout>();

pub(super) enum LabelSource {
    Cacheable,
    Private,
    Input,
}

#[derive(Default)]
pub struct TextBlock {
    layout: TextLayout,
    truncate_value: Option<Box<str>>,
    ellipsis: Option<Box<Layout<Option<Color>>>>,
    use_ellipsis: bool,
    prefix: usize,
    spans: Vec<Span>,
    scroll_y: f64,
    last_caret: Option<usize>,
    frame_at: Rect,
    fitted: bool,
    line_width: Option<f32>,
    broken: bool,
    measurements: [Option<(Option<f32>, Size<f32>)>; 2],
    pub(super) min: f32,
    pub(super) max: f32,
    pub offset: Vec2,
    pub caret: Option<Rect>,
    boundary_map: Vec<usize>,
    original_len: usize,
    pub placeholder: bool,
    fragment: RefCell<Option<(Color, Scene)>>,
}

impl Label {
    pub(super) fn is_none(&self) -> bool {
        matches!(self, Self::None)
    }

    pub(super) fn realized(&self) -> Option<&TextBlock> {
        match self {
            Self::Realized(block) => Some(block),
            _ => None,
        }
    }

    pub(super) fn realize(&mut self) -> Option<&mut TextBlock> {
        if let Self::Compact(_) = self {
            let Self::Compact(cached) = std::mem::take(self) else {
                unreachable!()
            };
            *self = Self::Realized(Box::new(TextBlock {
                original_len: cached.value.len(),
                min: cached.min,
                max: cached.max,
                broken: true,
                layout: TextLayout::Shared(cached),
                ..Default::default()
            }));
        }
        match self {
            Self::Realized(block) => Some(block),
            _ => None,
        }
    }

    pub(super) fn rebuild(
        &mut self,
        shaper: &mut Shaper,
        text: ValueForText<'_>,
        resolved: &Resolved,
        scale: f32,
        source: LabelSource,
        spans: Option<&str>,
        compact: bool,
    ) {
        if compact && source.cacheable(&text) {
            *self = Self::Compact(shaper.shape_label(text.value, resolved, scale, &[]));
            return;
        }
        if !matches!(self, Self::Realized(_)) {
            *self = Self::Realized(Box::default());
        }
        let Self::Realized(block) = self else {
            unreachable!()
        };
        if let Some(spans) = spans {
            block.set_spans(spans, resolved, text.value);
        }
        block.rebuild(shaper, text, resolved, scale, source);
    }

    pub(super) fn widths(&self) -> Option<(f32, f32)> {
        match self {
            Self::None => None,
            Self::Compact(cached) => Some((cached.min, cached.max)),
            Self::Realized(block) => Some((block.min, block.max)),
        }
    }
}

impl LabelSource {
    fn cacheable(&self, text: &ValueForText<'_>) -> bool {
        matches!(self, Self::Cacheable) && !text.password && text.value.len() <= 512
    }
}

impl TextBlock {
    pub(super) fn layout(&self) -> &Layout<Option<Color>> {
        match &self.layout {
            TextLayout::Empty => {
                static EMPTY: std::sync::LazyLock<Layout<Option<Color>>> =
                    std::sync::LazyLock::new(Layout::default);
                &EMPTY
            }
            TextLayout::Shared(label) => &label.layout,
            TextLayout::Owned(layout) => layout,
        }
    }

    fn layout_mut(&mut self, profile: &crate::app::FrameProfile) -> &mut Layout<Option<Color>> {
        match &self.layout {
            TextLayout::Empty => self.layout = TextLayout::Owned(Box::default()),
            TextLayout::Shared(label) => {
                profile.count(|c| c.text_detachments += 1);
                self.layout = TextLayout::Owned(Box::new(label.layout.clone()));
            }
            TextLayout::Owned(_) => {}
        }
        let TextLayout::Owned(layout) = &mut self.layout else {
            unreachable!()
        };
        layout
    }

    /// Update in place, reporting changes to metrics and brushes separately.
    pub fn set_spans(&mut self, encoded: &str, style: &Resolved, text: &str) -> (bool, bool) {
        if encoded.is_empty() && self.spans.is_empty() {
            return (false, false);
        }
        let mut count = 0;
        let mut metrics = false;
        let mut brushes = false;
        if !encoded.is_empty() {
            decode_spans(text, encoded, Some(style), |span| {
                if let Some(old) = self.spans.get_mut(count) {
                    brushes |= old.color != span.color;
                    old.color = span.color;
                    if *old != span {
                        *old = span;
                        metrics = true;
                    }
                } else {
                    self.spans.push(span);
                    metrics = true;
                }
                count += 1;
            })
            .expect("validated rich text");
        }
        metrics |= count != self.spans.len();
        self.spans.truncate(count);
        (metrics, brushes)
    }

    fn max_scroll(&self, content: Rect) -> f64 {
        (f64::from(self.layout().height()) - content.height()).max(0.0)
    }

    pub fn restore_scroll(&mut self, content: Rect) {
        self.scroll_y = self.scroll_y.clamp(0.0, self.max_scroll(content));
        self.offset.y = content.y0 - self.scroll_y;
    }

    pub fn scroll_by(&mut self, content: Rect, dy: f64) -> f64 {
        let old = self.scroll_y;
        self.scroll_y += dy;
        self.restore_scroll(content);
        let consumed = self.scroll_y - old;
        if let Some(rect) = &mut self.caret {
            *rect = *rect - Vec2::new(0., consumed);
        }
        consumed
    }

    pub fn position_multiline(&mut self, content: Rect, caret: usize, rect: Rect) {
        if self.last_caret != Some(caret) {
            // A wheel gesture may intentionally leave the caret offscreen.
            // Focus and reflow alone must not undo that gesture.
            if self.last_caret.is_some() || self.scroll_y == 0.0 {
                self.scroll_y = self.scroll_y.min(rect.y0).max(rect.y1 - content.height());
            }
            self.last_caret = Some(caret);
        }
        self.restore_scroll(content);
    }

    fn rebuild(
        &mut self,
        shaper: &mut Shaper,
        text: ValueForText<'_>,
        resolved: &Resolved,
        scale: f32,
        source: LabelSource,
    ) {
        let ValueForText {
            value,
            password,
            placeholder,
        } = text;
        let style = resolved.text;
        self.original_len = if placeholder { 0 } else { value.len() };
        self.placeholder = placeholder;
        self.boundary_map.clear();
        self.truncate_value = None;
        self.line_width = None;
        if source.cacheable(&text) {
            let cached = shaper.shape_label(value, resolved, scale, &self.spans);
            self.min = cached.min;
            self.max = cached.max;
            self.layout = TextLayout::Shared(cached);
            self.broken = true;
        } else {
            // Rebuilding replaces the glyphs; never detach by cloning stale data.
            if !matches!(self.layout, TextLayout::Owned(_)) {
                self.layout = TextLayout::Owned(Box::default());
            }
            let TextLayout::Owned(layout) = &mut self.layout else {
                unreachable!()
            };
            if password && !placeholder {
                let mut display = std::mem::take(&mut shaper.scratch);
                display.clear();
                self.boundary_map
                    .extend(value.grapheme_indices(true).map(|(idx, _)| idx));
                for _ in &self.boundary_map {
                    display.push('•');
                }
                self.boundary_map.push(value.len());
                shaper.shape(layout, &display, style, scale, None, &[]);
                shaper.scratch = display;
            } else {
                shaper.shape(layout, value, style, scale, None, &self.spans);
                if style.wrap == TextWrap::Truncate && !matches!(source, LabelSource::Input) {
                    self.truncate_value = Some(value.into());
                }
            }
            let widths = layout.calculate_content_widths();
            self.min = widths.min;
            self.max = widths.max;
            self.broken = false;
        }
        self.fitted = false;
        if style.wrap != TextWrap::Truncate || matches!(source, LabelSource::Input) {
            self.ellipsis = None;
        }
        self.measurements = [None; 2];
        self.use_ellipsis = false;
        self.caret = None;
        *self.fragment.get_mut() = None;
    }

    pub fn to_shaped(&self, original: usize) -> usize {
        if self.boundary_map.is_empty() {
            original.min(self.original_len)
        } else {
            self.boundary_map
                .partition_point(|&offset| offset <= original)
                .saturating_sub(1)
                * '•'.len_utf8()
        }
    }

    fn from_shaped(&self, index: usize) -> usize {
        if self.boundary_map.is_empty() {
            index.min(self.original_len)
        } else {
            self.boundary_map[(index / '•'.len_utf8()).min(self.boundary_map.len() - 1)]
        }
    }

    pub fn at_point(&self, point: Point) -> usize {
        let point = point - self.offset;
        let cursor = Cursor::from_point(self.visible(), point.x as f32, point.y as f32);
        if self.use_ellipsis && cursor.index() > self.prefix {
            return self.original_len;
        }
        self.from_shaped(cursor.index())
    }

    pub fn to_visible(&self, byte: usize) -> usize {
        if self.use_ellipsis && byte > self.prefix {
            self.prefix + '…'.len_utf8()
        } else {
            self.to_shaped(byte)
        }
    }

    pub fn move_lines(&self, byte: usize, lines: i32) -> usize {
        let selection =
            Selection::from_byte_index(self.layout(), self.to_shaped(byte), Affinity::Upstream);
        let focus = selection
            .move_lines(self.layout(), lines as isize, false)
            .focus();
        self.from_shaped(focus.index())
    }

    pub fn move_horizontal(
        &self,
        anchor: usize,
        caret: usize,
        direction: i32,
        word: bool,
        extend: bool,
    ) -> Option<usize> {
        let cursor =
            |byte| Cursor::from_byte_index(self.layout(), self.to_shaped(byte), Affinity::Upstream);
        let selection = Selection::new(cursor(anchor), cursor(caret));
        let layout = self.layout();
        let result = match (direction, word) {
            (-1, true) => selection.previous_visual_word(layout, extend),
            (1, true) => selection.next_visual_word(layout, extend),
            (-1, false) => selection.previous_visual(layout, extend),
            (1, false) => selection.next_visual(layout, extend),
            (-2, _) => selection.line_start(layout, extend),
            (2, _) => selection.line_end(layout, extend),
            _ => return None,
        };
        Some(self.from_shaped(result.focus().index()))
    }

    fn reflow(&mut self, width: Option<f32>, profile: &crate::app::FrameProfile) {
        if !self.broken || self.line_width != width {
            self.layout_mut(profile).break_all_lines(width);
            self.line_width = width;
            self.broken = true;
        }
    }

    fn measure_local(
        &mut self,
        limit: Option<f32>,
        profile: &crate::app::FrameProfile,
    ) -> Size<f32> {
        if let Some((_, size)) = self
            .measurements
            .iter()
            .flatten()
            .find(|(width, _)| *width == limit)
        {
            return *size;
        }
        profile.count(|c| {
            c.text_measured += 1;
            c.text_expensive_measures += 1;
        });
        self.reflow(limit, profile);
        let size = measured_size(self.layout());
        self.measurements[1] = self.measurements[0];
        self.measurements[0] = Some((limit, size));
        size
    }
}

impl Label {
    pub(super) fn measure(
        &mut self,
        width: Option<f32>,
        available: AvailableSpace,
        wrap: bool,
        scale: f32,
        reserve_caret: bool,
        profile: &crate::app::FrameProfile,
    ) -> Size<f32> {
        profile.count(|c| c.text_intrinsic_probes += 1);
        let room = width.or(match available {
            AvailableSpace::Definite(w) => Some(w),
            _ => None,
        });
        let limit = if wrap {
            match (room, available) {
                (Some(w), _) => Some(w.max(0.0)),
                (_, AvailableSpace::MinContent) => Some(self.widths().unwrap().0),
                _ => None,
            }
        } else {
            None
        };
        // Taffy snaps both edges to physical pixels. Don't hand back a
        // fractional intrinsic width that can wrap to another line on paint.
        let limit = limit.map(f32::floor);
        let shared = match self {
            Self::Compact(cached) => Some(&**cached),
            Self::Realized(block) => match &block.layout {
                TextLayout::Shared(cached) => Some(&**cached),
                _ => None,
            },
            Self::None => unreachable!("only labels have text metrics"),
        };
        let measured = if let Some(cached) = shared
            && limit.is_none_or(|w| w >= cached.max)
        {
            cached.single_line_size
        } else if let Some(cached) = shared
            && wrap
            && room.is_none()
            && available == AvailableSpace::MinContent
        {
            cached.min_content_size.get().unwrap_or_else(|| {
                profile.count(|c| {
                    c.text_measured += 1;
                    c.text_expensive_measures += 1;
                });
                let mut layout = cached.layout.clone();
                layout.break_all_lines(limit);
                let size = measured_size(&layout);
                cached.min_content_size.set(Some(size));
                size
            })
        } else {
            self.realize().unwrap().measure_local(limit, profile)
        };
        Size {
            width: room
                .filter(|_| wrap)
                .map_or(measured.width, |w| measured.width.min(w))
                + if reserve_caret { scale } else { 0.0 },
            height: measured.height,
        }
    }
}

impl TextBlock {
    pub fn needs_fit(&self, content: Rect, wrap: bool) -> bool {
        !self.fitted
            || self.frame_at != content
            || (matches!(self.layout, TextLayout::Owned(_))
                && self.line_width != wrap.then_some(content.width() as f32))
    }

    pub(super) fn fit(
        &mut self,
        shaper: &mut Shaper,
        style: TextStyle,
        scale: f32,
        content: Rect,
        wrap: bool,
    ) {
        shaper.profile.count(|c| c.text_fitted += 1);
        let width = content.width() as f32;
        let changed = !self.fitted || self.frame_at.width() as f32 != width;
        // Wrapped center/right alignment uses Parley's finite line width.
        let use_intrinsic = matches!(self.layout, TextLayout::Shared(_))
            && (!wrap || (self.max <= width && style.align == TextAlign::Left));
        if !use_intrinsic {
            self.reflow(wrap.then_some(width), &shaper.profile);
        }
        // Measuring an alternate width does not invalidate the painted glyphs
        // if the final line breaks are restored before drawing.
        if changed && (wrap || style.wrap == TextWrap::Truncate) {
            *self.fragment.get_mut() = None;
        }
        if changed && style.wrap == TextWrap::Truncate {
            self.use_ellipsis = self.max > width || self.layout().len() > 1;
            if self.use_ellipsis {
                let value = match &self.layout {
                    TextLayout::Empty => unreachable!("truncation requires a rebuilt label"),
                    // Truncation never soft-wraps, so promotion retains the
                    // shared source string until ellipsizing at the fitted width.
                    TextLayout::Shared(label) => &*label.value,
                    TextLayout::Owned(_) => self.truncate_value.as_deref().unwrap(),
                };
                self.prefix = shaper.ellipsize(
                    self.ellipsis.get_or_insert_with(|| {
                        shaper.profile.count(|c| c.text_ellipsis_created += 1);
                        Box::default()
                    }),
                    value,
                    style,
                    scale,
                    width,
                    &self.spans,
                );
            } else {
                self.ellipsis = None;
            }
        }
        self.frame_at = content;
        self.fitted = true;
    }

    pub fn draw(&self, target: &mut impl PaintScene, origin: Affine, ink: Color) {
        let mut cache = self.fragment.borrow_mut();
        if cache
            .as_ref()
            .is_none_or(|(cached_ink, _)| *cached_ink != ink)
        {
            let mut fragment = cache
                .take()
                .map_or_else(Scene::new, |(_, fragment)| fragment);
            fragment.reset();
            draw_label(&mut fragment, self.visible(), Affine::IDENTITY, ink);
            *cache = Some((ink, fragment));
        }
        if let Some((_, fragment)) = cache.as_ref() {
            fragment.replay(target, origin);
        }
    }

    pub fn visible(&self) -> &Layout<Option<Color>> {
        if self.use_ellipsis {
            self.ellipsis.as_ref().unwrap()
        } else {
            self.layout()
        }
    }
}

pub(super) fn frame(
    layout: &Layout<Option<Color>>,
    content: Rect,
    style: TextStyle,
    wrap: bool,
    multiline: bool,
    caret: Option<Rect>,
) -> Vec2 {
    let text_width = f64::from(layout.full_width());
    let text_height = f64::from(layout.height());
    let extra = (content.width() - text_width).max(0.0);
    let mut x = content.x0
        + if wrap {
            0.0
        } else {
            match style.align {
                TextAlign::Start if layout.is_rtl() => extra,
                TextAlign::Start | TextAlign::Left => 0.0,
                TextAlign::Center => extra / 2.0,
                TextAlign::Right => extra,
            }
        };
    let mut y = if multiline {
        content.y0.round()
    } else {
        (content.y0 + (content.height() - text_height) / 2.0).round()
    };
    if let Some(caret) = caret {
        if x + caret.x0 < content.x0 {
            x = content.x0 - caret.x0;
        }
        if x + caret.x1 > content.x1 {
            x = content.x1 - caret.x1;
        }
        if y + caret.y0 < content.y0 {
            y = content.y0 - caret.y0;
        }
        if y + caret.y1 > content.y1 {
            y = content.y1 - caret.y1;
        }
    }
    Vec2::new(x, y)
}

pub(super) fn caret_rect(
    layout: &Layout<Option<Color>>,
    index: usize,
    scale: f64,
    size: f32,
    placeholder: bool,
) -> Rect {
    let width = scale.max(1.0);
    if !placeholder {
        let caret = Cursor::from_byte_index(layout, index, Affinity::Upstream)
            .geometry(layout, width as f32);
        if caret.y1 > caret.y0 {
            return Rect::new(caret.x0, caret.y0, caret.x1, caret.y1);
        }
    }
    let height = f64::from(size) * scale;
    let top = (f64::from(layout.height()) - height).max(0.0) / 2.0;
    Rect::new(0.0, top, width, top + height)
}

struct SelectionLine {
    line: usize,
    rect: Rect,
}

fn snap_selection_rect(r: Rect, transform: Affine) -> Rect {
    let [a, b, c, d, tx, ty] = transform.as_coeffs();
    if b == 0.0 && c == 0.0 && (a - 1.0).abs() < 1e-6 && (d - 1.0).abs() < 1e-6 {
        let snap = |v: f64, o: f64| (v + o).round() - o;
        Rect::new(
            snap(r.x0, tx),
            snap(r.y0, ty),
            snap(r.x1, tx),
            snap(r.y1, ty),
        )
    } else {
        r
    }
}

fn paired_neighbor(rects: &[SelectionLine], index: usize, target_line: usize) -> Option<Rect> {
    let curr = rects[index].rect;
    let mut found = None;
    let mut count = 0usize;
    for item in rects.iter().filter(|item| item.line == target_line) {
        if item.rect.x1 > curr.x0 && curr.x1 > item.rect.x0 {
            found = Some(item.rect);
            count += 1;
        }
    }
    let neighbor = (count == 1).then_some(found?)?;
    // Only connect 1-to-1 overlapping runs so disjoint BiDi segments never collide.
    let reverse_count = rects
        .iter()
        .filter(|item| item.line == rects[index].line)
        .filter(|item| item.rect.x1 > neighbor.x0 && neighbor.x1 > item.rect.x0)
        .count();
    (reverse_count == 1).then_some(neighbor)
}

pub(super) fn draw_selection(
    target: &mut impl Target,
    label: &Layout<Option<Color>>,
    transform: Affine,
    (anchor, caret): (usize, usize),
    color: Color,
    scale: f64,
) {
    let anchor = Cursor::from_byte_index(label, anchor, Affinity::Downstream);
    let caret = Cursor::from_byte_index(label, caret, Affinity::Upstream);
    let mut raw: Vec<SelectionLine> = Vec::new();
    Selection::new(anchor, caret).geometry_with(label, |r, line| {
        let mut rect = snap_selection_rect(Rect::new(r.x0, r.y0, r.x1, r.y1), transform);
        if rect.y1 <= rect.y0 {
            return;
        }
        if rect.width() < 1.0 {
            let stub = (rect.height() * 0.35).round().max(4.0);
            rect.x1 = rect.x0 + stub;
        }
        raw.push(SelectionLine { line, rect });
    });
    if raw.is_empty() {
        return;
    }
    raw.sort_by(|a, b| {
        a.line
            .cmp(&b.line)
            .then_with(|| a.rect.x0.total_cmp(&b.rect.x0))
    });
    // Merge touching/overlapping runs on the same visual line.
    let mut lines: Vec<SelectionLine> = Vec::with_capacity(raw.len());
    for item in raw {
        if let Some(last) = lines.last_mut()
            && last.line == item.line
            && item.rect.x0 <= last.rect.x1 + 1.0
        {
            last.rect.x1 = last.rect.x1.max(item.rect.x1);
            last.rect.y0 = last.rect.y0.min(item.rect.y0);
            last.rect.y1 = last.rect.y1.max(item.rect.y1);
        } else {
            lines.push(item);
        }
    }
    // Snap adjacent lines together when within 1.5px to prevent translucent seams.
    for i in 1..lines.len() {
        if lines[i].line == lines[i - 1].line + 1 {
            let prev_y1 = lines[i - 1].rect.y1;
            if (lines[i].rect.y0 - prev_y1).abs() <= 1.5 {
                let target_line = lines[i].line;
                for item in &mut lines[i..] {
                    if item.line != target_line {
                        break;
                    }
                    if item.rect.y1 > prev_y1 {
                        item.rect.y0 = prev_y1;
                    }
                }
            }
        }
    }

    let base_r = (4.0 * scale).round().max(2.0);
    for i in 0..lines.len() {
        let curr = lines[i].rect;
        let line = lines[i].line;
        let prev = line
            .checked_sub(1)
            .and_then(|p| paired_neighbor(&lines, i, p))
            .filter(|p| (p.y1 - curr.y0).abs() < 1e-3);
        let next = paired_neighbor(&lines, i, line + 1).filter(|n| (curr.y1 - n.y0).abs() < 1e-3);
        let max_r = base_r
            .min((curr.height() / 2.0).floor())
            .min((curr.width() / 2.0).floor());
        let tl = match prev {
            Some(p) if curr.x0 < p.x0 => max_r.min(((p.x0 - curr.x0) / 2.0).floor()),
            Some(_) => 0.0,
            None => max_r,
        };
        let tr = match prev {
            Some(p) if curr.x1 > p.x1 => max_r.min(((curr.x1 - p.x1) / 2.0).floor()),
            Some(_) => 0.0,
            None => max_r,
        };
        let bl = match next {
            Some(n) if curr.x0 < n.x0 => max_r.min(((n.x0 - curr.x0) / 2.0).floor()),
            Some(_) => 0.0,
            None => max_r,
        };
        let br = match next {
            Some(n) if curr.x1 > n.x1 => max_r.min(((curr.x1 - n.x1) / 2.0).floor()),
            Some(_) => 0.0,
            None => max_r,
        };
        if tl <= 0.0 && tr <= 0.0 && br <= 0.0 && bl <= 0.0 {
            target.rect(transform, curr, color);
        } else {
            target.rounded(
                transform,
                BoxShape::round(curr.to_rounded_rect(RoundedRectRadii::new(tl, tr, br, bl))),
                color,
            );
        }

        // Concave inner fillets at the shared boundary with `prev`.
        if let Some(p) = prev {
            let y = curr.y0;
            if curr.x0 < p.x0 {
                let rf = base_r
                    .min(((p.x0 - curr.x0) / 2.0).floor())
                    .min((p.height() / 2.0).floor());
                if rf >= 1.0 {
                    target.fillet(transform, Rect::new(p.x0 - rf, y - rf, p.x0, y), 0, color);
                }
            } else if p.x0 < curr.x0 {
                let rf = base_r
                    .min(((curr.x0 - p.x0) / 2.0).floor())
                    .min((curr.height() / 2.0).floor());
                if rf >= 1.0 {
                    target.fillet(
                        transform,
                        Rect::new(curr.x0 - rf, y, curr.x0, y + rf),
                        3,
                        color,
                    );
                }
            }
            if curr.x1 > p.x1 {
                let rf = base_r
                    .min(((curr.x1 - p.x1) / 2.0).floor())
                    .min((p.height() / 2.0).floor());
                if rf >= 1.0 {
                    target.fillet(transform, Rect::new(p.x1, y - rf, p.x1 + rf, y), 1, color);
                }
            } else if p.x1 > curr.x1 {
                let rf = base_r
                    .min(((p.x1 - curr.x1) / 2.0).floor())
                    .min((curr.height() / 2.0).floor());
                if rf >= 1.0 {
                    target.fillet(
                        transform,
                        Rect::new(curr.x1, y, curr.x1 + rf, y + rf),
                        2,
                        color,
                    );
                }
            }
        }
    }
}

// CoreText/FreeType-style optical stem darkening (per-side outline expansion in
// run pixels) paired with synthetic bold. Stronger on dark-on-light text to
// counter bright-background irradiation and gamma-1.8 compositing; tapers to 0
// on large display headings and quantizes luminance into 5 bins for atlas reuse.
pub(super) fn glyph_embolden(font_size: f32, ink: Color, synthetic_bold: bool) -> Vec2 {
    let size = f64::from(font_size);
    let [r, g, b, _] = ink.components.map(f64::from);
    let luma = (0.2126 * r + 0.7152 * g + 0.0722 * b).clamp(0.0, 1.0);
    let dark_weight = ((1.0 - luma) * 4.0).round() / 4.0;
    let ramp_up = ((size - 6.0) / 6.0).clamp(0.0, 1.0);
    let ramp_down = ((48.0 - size) / 20.0).clamp(0.0, 1.0);
    let darken_x = (size * 0.011).min(0.18) * ramp_up * ramp_down * dark_weight;
    let darken_y = darken_x * 0.45;
    let (synth_x, synth_y) = if synthetic_bold {
        let s = size / 48.0;
        (s, s * 0.5)
    } else {
        (0.0, 0.0)
    };
    Vec2::new(darken_x + synth_x, darken_y + synth_y)
}

pub(super) fn draw_label(
    target: &mut impl Target,
    label: &Layout<Option<Color>>,
    origin: Affine,
    ink: Color,
) {
    for line in label.lines() {
        for entry in line.items() {
            if let PositionedLayoutItem::GlyphRun(glyphs) = entry {
                let run = glyphs.run();
                let ink = glyphs.style().brush.unwrap_or(ink);
                let embolden = glyph_embolden(run.font_size(), ink, run.synthesis().embolden());
                target.glyph_run(
                    run.font(),
                    run.font_size(),
                    bytemuck::cast_slice(run.normalized_coords()),
                    embolden,
                    ink,
                    origin,
                    run.synthesis()
                        .skew()
                        .map(|angle| Affine::skew(-f64::from(angle.to_radians().tan()), 0.0)),
                    glyphs.positioned_glyphs().map(|glyph| Glyph {
                        id: glyph.id.into(),
                        x: glyph.x,
                        y: glyph.y,
                    }),
                );
                let metrics = run.font_metrics();
                for (enabled, offset, size) in [
                    (
                        glyphs.style().underline.is_some(),
                        metrics.underline_offset,
                        metrics.underline_size,
                    ),
                    (
                        glyphs.style().strikethrough.is_some(),
                        metrics.strikethrough_offset,
                        metrics.strikethrough_size,
                    ),
                ] {
                    if !enabled {
                        continue;
                    }
                    let thickness = f64::from(size).round().max(1.0);
                    let top = f64::from(glyphs.baseline() - offset).round();
                    let y = top + thickness * 0.5;
                    let x0 = f64::from(glyphs.offset());
                    let underline = Line::new((x0, y), (x0 + f64::from(glyphs.advance()), y));
                    target.line(origin, underline, thickness, ink);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_layout_is_lazy_until_mutated() {
        let mut label = TextBlock::default();
        assert_eq!(label.layout().height(), 0.);
        assert!(matches!(label.layout, TextLayout::Empty));
        label.layout_mut(&Default::default());
        assert!(matches!(label.layout, TextLayout::Owned(_)));
    }

    #[test]
    fn input_edits_reuse_owned_layout_and_match_fresh_selection_geometry() {
        let mut shaper = Shaper::default();
        let mut style = Resolved::default();
        style.text.wrap = TextWrap::Wrap;
        let mut edited = TextBlock::default();
        let mut address = None;
        for value in ["", "a", "a\nשלום", "one two three\nfour", ""] {
            let mut fresh = TextBlock::default();
            for block in [&mut edited, &mut fresh] {
                block.rebuild(
                    &mut shaper,
                    ValueForText {
                        value,
                        password: false,
                        placeholder: false,
                    },
                    &style,
                    1.,
                    LabelSource::Input,
                );
                block.fit(
                    &mut shaper,
                    style.text,
                    1.,
                    Rect::new(0., 0., 48., 80.),
                    true,
                );
                assert!(block.ellipsis.is_none());
            }
            let TextLayout::Owned(layout) = &edited.layout else {
                panic!("input must own its layout");
            };
            let ptr = std::ptr::from_ref(&**layout);
            assert_eq!(*address.get_or_insert(ptr), ptr);
            let geometry = |block: &TextBlock| {
                let layout = block.layout();
                let mut rects = Vec::new();
                Selection::new(
                    Cursor::from_byte_index(layout, 0, Affinity::Downstream),
                    Cursor::from_byte_index(layout, value.len(), Affinity::Upstream),
                )
                .geometry_with(layout, |r, _| rects.push((r.x0, r.y0, r.x1, r.y1)));
                (measured_size(layout), rects)
            };
            assert_eq!(geometry(&edited), geometry(&fresh));
        }
    }

    #[test]
    fn ellipsis_is_lazy_reused_and_released_when_text_fits() {
        let mut shaper = Shaper::default();
        let mut style = Resolved::default();
        style.text.wrap = TextWrap::Truncate;
        let mut block = TextBlock::default();
        let mut previous = None;
        for value in ["a", "first long caption", "second long caption"] {
            block.rebuild(
                &mut shaper,
                ValueForText {
                    value,
                    password: false,
                    placeholder: false,
                },
                &style,
                1.,
                LabelSource::Cacheable,
            );
            block.fit(
                &mut shaper,
                style.text,
                1.,
                Rect::new(0., 0., 30., 32.),
                false,
            );
            if value == "a" {
                assert!(block.ellipsis.is_none());
                continue;
            }
            let ptr = std::ptr::from_ref(block.ellipsis.as_deref().unwrap());
            assert_eq!(*previous.get_or_insert(ptr), ptr);
        }
        block.fit(
            &mut shaper,
            style.text,
            1.,
            Rect::new(0., 0., 400., 32.),
            false,
        );
        assert!(block.ellipsis.is_none());
    }

    #[test]
    fn rich_ranges_validate_utf8_coverage_count_and_bytes() {
        assert!(validate_spans("界", "v1;1,b;2").is_err());
        assert!(validate_spans("hi", "v1;1").is_err());
        assert!(validate_spans("hi", "v1;2,#4294967296").is_err());
        assert!(validate_spans("hi", "v1;2,@accent,#0").is_err());
        assert!(validate_spans("", &format!("v1{}", ";0".repeat(256))).is_ok());
        assert!(validate_spans("", &format!("v1{}", ";0".repeat(257))).is_err());
        assert!(validate_spans("a", &format!("v1;1,@{}", "x".repeat(32768))).is_err());
        assert!(validate_spans(&"a".repeat(65536), "v1;65536").is_ok());
        assert!(validate_spans(&"a".repeat(65537), "v1;65537").is_err());
    }

    #[test]
    fn fuzz_span_mutations_only_emit_complete_utf8_ranges() {
        let mut seed = crate::app::test_seed::Seed(0x42de_11af);
        let text = "界\u{1f680}e\u{301}語".repeat(5);
        for i in 0..512 {
            let cut = seed.below(text.len() + 1);
            let tail = text.len() - cut;
            let (length, valid) = match i % 8 {
                0 => ("-1".into(), false),
                1 => ("4294967296".into(), false),
                2 => ("18446744073709551616".into(), false),
                3 => ("界".into(), false),
                _ => (cut.to_string(), text.is_char_boundary(cut)),
            };
            let empty = seed.below(270);
            let encoded = format!("v1;{length},b;{tail},@accent{}", ";0,i".repeat(empty));
            let mut end = 0;
            let result = decode_spans(&text, &encoded, None, |span| {
                assert_eq!(span.range.start, end);
                assert!(!text.get(span.range.clone()).unwrap().is_empty());
                end = span.range.end;
            });
            assert_eq!(result.is_ok(), valid && empty <= 254, "{encoded}");
            if result.is_ok() {
                assert_eq!(end, text.len());
            }
        }
    }

    fn caption(shaper: &mut Shaper, style: &Resolved, source: LabelSource) -> TextBlock {
        let mut label = TextBlock::default();
        label.rebuild(
            shaper,
            ValueForText {
                value: "one two three\nfour",
                password: false,
                placeholder: false,
            },
            style,
            1.,
            source,
        );
        label
    }

    #[test]
    fn compact_probes_match_eager_until_local_reflow() {
        let mut shaper = Shaper::default();
        shaper.profile = crate::app::FrameProfile::enabled();
        let style = Resolved::default();
        for value in ["one two three", "one two\nthree four"] {
            let cached = shaper.shape_label(value, &style, 1.25, &[]);
            let mut lazy = Label::Compact(cached.clone());
            let mut eager = Label::Compact(cached.clone());
            eager.realize();
            shaper.profile.take();
            for (width, space, wrap) in [
                (None, AvailableSpace::MaxContent, true),
                (None, AvailableSpace::MinContent, true),
                (None, AvailableSpace::Definite(cached.max.ceil()), true),
                (Some(13.75), AvailableSpace::MinContent, false),
                (Some(24.75), AvailableSpace::MaxContent, true),
            ] {
                assert!(matches!(lazy, Label::Compact(_)));
                let probe = |label: &mut Label| {
                    let size = label.measure(width, space, wrap, 1.25, false, &shaper.profile);
                    (size.width.to_bits(), size.height.to_bits())
                };
                assert_eq!(probe(&mut lazy), probe(&mut eager));
            }
            assert!(matches!(
                lazy.realized().unwrap().layout,
                TextLayout::Owned(_)
            ));
            let mut sibling = Label::Compact(cached.clone());
            let TextLayout::Shared(shared) = &sibling.realize().unwrap().layout else {
                panic!()
            };
            assert!(Rc::ptr_eq(shared, &cached));
            assert_eq!(shared.layout.len(), value.lines().count());
            let counts = shaper.profile.take();
            assert_eq!((counts.text_shaped, counts.text_detachments), (0, 2));
        }
    }

    #[test]
    fn shared_min_content_matches_owned_without_detaching_siblings() {
        let mut shaper = Shaper::default();
        shaper.profile = crate::app::FrameProfile::enabled();
        for value in ["Caption", "one two three\nfour"] {
            let mut make = |source| {
                let mut block = TextBlock::default();
                block.rebuild(
                    &mut shaper,
                    ValueForText {
                        value,
                        password: false,
                        placeholder: false,
                    },
                    &Resolved::default(),
                    1.,
                    source,
                );
                Label::Realized(Box::new(block))
            };
            let mut owned = make(LabelSource::Private);
            let mut first = make(LabelSource::Cacheable);
            let mut sibling = make(LabelSource::Cacheable);
            let probe = |block: &mut Label, space| {
                block.measure(None, space, true, 1., false, &shaper.profile)
            };
            let min = AvailableSpace::MinContent;
            let wide = AvailableSpace::Definite(first.widths().unwrap().1.ceil());
            let expected = [probe(&mut owned, min), probe(&mut owned, wide)];
            for (index, block) in [&mut first, &mut sibling].into_iter().enumerate() {
                assert_eq!([probe(block, min), probe(block, wide)], expected);
                assert!(matches!(
                    block.realized().unwrap().layout,
                    TextLayout::Shared(_)
                ));
                let counts = shaper.profile.take();
                if index == 1 {
                    assert_eq!(counts.text_measured, 0);
                }
            }
        }
    }

    #[test]
    fn shared_intrinsic_probes_preserve_hard_breaks_and_detach_only_for_soft_wrap() {
        let mut shaper = Shaper::default();
        shaper.profile = crate::app::FrameProfile::enabled();
        for wrap in [false, true] {
            let mut style = Resolved::default();
            style.text.wrap = if wrap {
                TextWrap::Wrap
            } else {
                TextWrap::NoWrap
            };
            style.text.align = TextAlign::Left;
            let sibling = caption(&mut shaper, &style, LabelSource::Cacheable);
            let mut reference =
                Label::Realized(Box::new(caption(&mut shaper, &style, LabelSource::Private)));
            let width = sibling.max.ceil();
            let room = AvailableSpace::Definite(width);
            let expected = reference.measure(None, room, wrap, 1.25, true, &shaper.profile);
            shaper.profile.take();
            let mut label = Label::Realized(Box::new(caption(
                &mut shaper,
                &style,
                LabelSource::Cacheable,
            )));
            for available in [AvailableSpace::MaxContent, room] {
                assert_eq!(
                    label.measure(None, available, wrap, 1.25, true, &shaper.profile),
                    expected
                );
            }
            let rect = Rect::new(0., 0., width.into(), 100.);
            let block = label.realize().unwrap();
            block.fit(&mut shaper, style.text, 1., rect, wrap);
            assert!(!block.needs_fit(rect, wrap));
            let (TextLayout::Shared(a), TextLayout::Shared(b)) = (&block.layout, &sibling.layout)
            else {
                panic!("intrinsic probes must retain the cached layout");
            };
            assert!(Rc::ptr_eq(a, b));
            let counts = shaper.profile.take();
            assert_eq!(
                (
                    counts.text_cache_hits,
                    counts.text_shaped,
                    counts.text_measured
                ),
                (1, 0, 0)
            );
            if wrap {
                let narrow = label.measure(Some(24.), room, true, 1., false, &shaper.profile);
                assert!(narrow.height > expected.height);
                let block = label.realize().unwrap();
                assert!(matches!(block.layout, TextLayout::Owned(_)));
                block.fit(
                    &mut shaper,
                    style.text,
                    1.,
                    Rect::new(0., 0., 32., 100.),
                    true,
                );
                assert_eq!(shaper.profile.take().text_detachments, 1);
                assert!(matches!(sibling.layout, TextLayout::Shared(_)));
                assert_eq!(sibling.visible().len(), 2);
                assert_eq!(measured_size(sibling.visible()).height, expected.height);
            }
        }
    }

    #[test]
    fn fitting_wide_wrapped_lines_aligns_each_hard_line_at_the_frame_width() {
        let mut shaper = Shaper::default();
        for align in [TextAlign::Center, TextAlign::Right] {
            let mut style = Resolved::default();
            style.text.wrap = TextWrap::Wrap;
            style.text.align = align;
            let mut cached = caption(&mut shaper, &style, LabelSource::Cacheable);
            let mut owned = caption(&mut shaper, &style, LabelSource::Private);
            let rect = Rect::new(0., 0., 400., 100.);
            let positions = |label: &TextBlock| {
                label
                    .visible()
                    .lines()
                    .map(|line| line.metrics().offset)
                    .collect::<Vec<_>>()
            };
            for label in [&mut cached, &mut owned] {
                label.fit(&mut shaper, style.text, 1., rect, true);
            }
            assert!(positions(&owned)[0] > 0.);
            assert_eq!(positions(&cached), positions(&owned));
        }
    }

    #[test]
    fn cached_shapes_isolate_styles_and_rebreak_at_the_current_width() {
        let mut shaper = Shaper::default();
        shaper.profile = crate::app::FrameProfile::enabled();
        let font = shaper.font("monospace");
        let mut label = TextBlock::default();
        let value = "one two three";
        let base = Resolved::default();
        let mut rebuild = |shaper: &mut Shaper, style: &Resolved, scale, spans: &str, width| {
            label.set_spans(spans, style, value);
            label.rebuild(
                shaper,
                ValueForText {
                    value,
                    password: false,
                    placeholder: false,
                },
                style,
                scale,
                LabelSource::Cacheable,
            );
            label.fit(
                shaper,
                style.text,
                scale,
                Rect::new(0., 0., width, 200.),
                true,
            );
            (shaper.profile.take().text_shaped, label.visible().len())
        };
        assert_eq!(rebuild(&mut shaper, &base, 1., "", 400.), (1, 1));
        let (shaped, lines) = rebuild(&mut shaper, &base, 1., "", 30.);
        assert_eq!(shaped, 0);
        assert!(lines > 1);
        for change in [
            |s: &mut Resolved| s.text.size += 5.,
            |s: &mut Resolved| s.text.base_direction = parley::BaseDirection::Rtl,
            |s: &mut Resolved| s.ink = Some(Color::BLACK),
            |s: &mut Resolved| s.max_width = Dimension::Px(60.),
            |s: &mut Resolved| s.text.wrap = TextWrap::Wrap,
        ] {
            let mut style = base.clone();
            change(&mut style);
            assert_eq!(rebuild(&mut shaper, &style, 1., "", 400.).0, 1);
            assert_eq!(rebuild(&mut shaper, &style, 1., "", 400.).0, 0);
        }
        let mut other = base.clone();
        other.text.font = font;
        assert_eq!(rebuild(&mut shaper, &other, 1., "", 400.).0, 1);
        assert_eq!(rebuild(&mut shaper, &base, 2., "", 400.).0, 1);
        for spans in ["v1;13,b", "v1;13,i", "v1;13,#4278190335", "v1;13,#255"] {
            assert_eq!(rebuild(&mut shaper, &base, 1., spans, 400.).0, 1);
            assert_eq!(rebuild(&mut shaper, &base, 1., spans, 400.).0, 0);
        }
        shaper.refresh_fonts();
        assert_eq!(rebuild(&mut shaper, &base, 1., "", 400.).0, 1);
    }

    #[test]
    fn label_ring_evicts_oldest_at_either_bound() {
        for width in [1, 512] {
            let value = "x".repeat(width);
            let bytes = LabelCache::charge(&value, &[]);
            let capacity = LABEL_LIMIT.min(LABEL_BYTES / bytes);
            let mut cache = LabelCache::default();
            for key in 0..=capacity as u64 {
                cache.insert(
                    key,
                    Rc::new(CachedLabel {
                        value: value.as_str().into(),
                        spans: Box::default(),
                        style: LabelStyle {
                            text: TextStyle::default(),
                            ink: None,
                            max_width: Dimension::Auto,
                            scale_bits: 1f32.to_bits(),
                        },
                        layout: Layout::default(),
                        min: 0.,
                        max: 0.,
                        single_line_size: Size::ZERO,
                        min_content_size: Cell::new(None),
                        bytes,
                    }),
                );
            }
            assert!(!cache.entries.contains_key(&0));
            assert!(cache.entries.contains_key(&1));
            assert_eq!(cache.entries.len(), capacity);
            assert_eq!(cache.fifo.len(), capacity);
            assert_eq!(cache.bytes, bytes * capacity);
            assert!(cache.bytes <= LABEL_BYTES);
        }
    }

    #[test]
    fn rich_paragraph_preserves_ranges_across_wrap_and_truncation() {
        let mut shaper = Shaper::default();
        let mut label = TextBlock::default();
        let mut style = Resolved::default();
        style.text.wrap = TextWrap::Wrap;
        let value = "Bold italic שלום code";
        let encoded = "v1;5,b,u,@accent;7,i,s,#4278190335;9;4,m";
        label.set_spans(encoded, &style, value);
        label.rebuild(
            &mut shaper,
            ValueForText {
                value,
                password: false,
                placeholder: false,
            },
            &style,
            1.,
            LabelSource::Cacheable,
        );
        let box_rect = Rect::new(0., 0., 68., 200.);
        label.fit(&mut shaper, style.text, 1., box_rect, true);
        assert!(label.visible().len() > 1);
        let mut underline = false;
        let mut strike = false;
        let mut rtl = false;
        for line in label.visible().lines() {
            for item in line.items() {
                if let PositionedLayoutItem::GlyphRun(glyphs) = item {
                    let run = glyphs.style();
                    underline |=
                        run.underline.is_some() && run.brush == style.palette.color("accent");
                    strike |= run.strikethrough.is_some()
                        && run.brush == Some(Color::from_rgb8(255, 0, 0));
                    rtl |= glyphs.run().is_rtl();
                }
            }
        }
        assert!(underline && strike && rtl);
        let mut fragment = Scene::new();
        label.draw(&mut fragment, Affine::IDENTITY, Color::BLACK);
        style.text.wrap = TextWrap::Truncate;
        label.rebuild(
            &mut shaper,
            ValueForText {
                value,
                password: false,
                placeholder: false,
            },
            &style,
            1.,
            LabelSource::Cacheable,
        );
        label.fit(
            &mut shaper,
            style.text,
            1.,
            Rect::new(0., 0., 58., 30.),
            false,
        );
        assert!(label.use_ellipsis && value.is_char_boundary(label.prefix));
        assert_eq!(label.to_visible(value.len()), label.prefix + '…'.len_utf8());
        assert_eq!(label.at_point(Point::new(500., 1.)), value.len());
        style.high_contrast = true;
        label.set_spans(encoded, &style, value);
        assert!(label.spans[1].color.is_none());
    }

    #[test]
    fn repeated_intrinsic_measurement_preserves_wrapped_paint_layout() {
        let mut shaper = Shaper::default();
        let mut label = TextBlock::default();
        let mut resolved = Resolved::default();
        resolved.text.wrap = TextWrap::Wrap;
        let style = resolved.text;
        let value = "one two three four five six seven";
        label.rebuild(
            &mut shaper,
            ValueForText {
                value,
                password: false,
                placeholder: false,
            },
            &resolved,
            1.0,
            LabelSource::Private,
        );
        let mut label = Label::Realized(Box::new(label));
        let narrow = label.measure(
            Some(32.0),
            AvailableSpace::MaxContent,
            true,
            1.0,
            false,
            &shaper.profile,
        );
        let wide = Rect::new(0.0, 0.0, 440.0, 100.0);
        let block = label.realize().unwrap();
        block.fit(&mut shaper, style, 1.0, wide, true);
        assert!(narrow.height > block.visible().height());
        assert_eq!(
            label.measure(
                Some(32.0),
                AvailableSpace::MaxContent,
                true,
                1.0,
                false,
                &shaper.profile
            ),
            narrow
        );
        let label = label.realize().unwrap();
        assert_eq!(label.visible().len(), 1);

        let narrow = Rect::new(0.0, 0.0, 32.0, 100.0);
        assert!(label.needs_fit(narrow, true));
        label.fit(&mut shaper, style, 1.0, narrow, true);
        assert!(label.visible().len() > 1);
    }

    fn assert_same_text(a: &Layout<Option<Color>>, b: &Layout<Option<Color>>) {
        use anyrender::ImageRenderer;
        use anyrender_vello_cpu::VelloCpuImageRenderer;
        assert_eq!(measured_size(a), measured_size(b));
        assert_eq!(a.len(), b.len());
        for (left, right) in a.lines().zip(b.lines()) {
            assert_eq!(left.text_range(), right.text_range());
            assert_eq!(left.break_reason(), right.break_reason());
            let mut items = right.items();
            for item in left.items() {
                let (PositionedLayoutItem::GlyphRun(x), Some(PositionedLayoutItem::GlyphRun(y))) =
                    (item, items.next())
                else {
                    panic!("different runs")
                };
                assert_eq!(x.run().font().data.id(), y.run().font().data.id());
                assert_eq!(x.run().font().index, y.run().font().index);
                assert_eq!(x.run().normalized_coords(), y.run().normalized_coords());
                assert!(x.glyphs().eq(y.glyphs()));
                assert!(x.positioned_glyphs().eq(y.positioned_glyphs()));
            }
            assert!(items.next().is_none());
        }
        let pixels = |layout: &Layout<Option<Color>>| {
            let mut renderer = VelloCpuImageRenderer::new(320, 256);
            let mut pixels = Vec::new();
            renderer.render_to_vec(
                |target| draw_label(target, layout, Affine::IDENTITY, Color::BLACK),
                &mut pixels,
            );
            pixels
        };
        assert!(pixels(a) == pixels(b));
    }

    #[test]
    fn ascii_matches_full_stack() {
        let mut shaper = Shaper::default();
        let full = shaper.font(DEFAULT_STACK);
        let text = "  fi fl ffi !?.,:; ()[] / 0123456789   ~ ";
        for weight in [400., 500., 600., 700.] {
            for italic in [false, true] {
                for scale in [1., 1.25, 1.5, 2.] {
                    let style = TextStyle {
                        weight,
                        italic,
                        tabular_nums: true,
                        locale: Some(parley::Language::parse("en").unwrap()),
                        ..Default::default()
                    };
                    let mut a = Layout::default();
                    let mut b = Layout::default();
                    shaper.shape(&mut a, text, style, scale, None, &[]);
                    shaper.shape(
                        &mut b,
                        text,
                        TextStyle {
                            font: full,
                            ..style
                        },
                        scale,
                        None,
                        &[],
                    );
                    a.break_all_lines(Some(260.));
                    b.break_all_lines(Some(260.));
                    assert_same_text(&a, &b);
                }
            }
        }
        assert!(shaper.ascii_families.values().any(Option::is_some));
    }

    #[test]
    fn ascii_bypasses_and_subset_fallback() {
        use parley::fontique::{Collection, CollectionOptions, GenericFamily};
        let mut shaper = Shaper::default();
        let mut layout = Layout::default();
        let style = TextStyle::default();
        for value in [
            "中文", "café", "e\u{301}", "🚀", "שלום", "a\tb", "a\nb", "\0", "\x7f",
        ] {
            shaper.shape(&mut layout, value, style, 1., None, &[]);
        }
        for flag in 0..3 {
            let span = Span {
                range: 0..1,
                bold: flag == 0,
                italic: flag == 1,
                code: flag == 2,
                ..Default::default()
            };
            shaper.shape(&mut layout, "Ab", style, 1., None, &[span]);
        }
        let full = shaper.font(DEFAULT_STACK);
        shaper.shape(
            &mut layout,
            "ASCII",
            TextStyle {
                font: full,
                ..style
            },
            1.,
            None,
            &[],
        );
        assert!(shaper.ascii_families.is_empty());

        let mut collection = Collection::new(CollectionOptions {
            system_fonts: false,
            ..Default::default()
        });
        let bytes = include_bytes!("../../../../../examples/priv/assets/glui-grid.ttf");
        let faces = collection.register_fonts(Blob::new(std::sync::Arc::new(bytes.to_vec())), None);
        collection.set_generic_families(GenericFamily::SystemUi, std::iter::once(faces[0].0));
        shaper.fonts.collection = collection;
        for value in ["COAST", "COAST ~"] {
            shaper.shape(&mut layout, value, style, 1., None, &[]);
            assert!(shaper.ascii_families[&(style.weight.to_bits(), false)].is_none());
        }
        shaper.refresh_fonts();
        assert!(shaper.ascii_families.is_empty());
    }

    #[test]
    fn surface_runs_keep_physical_size_and_start_each_line_at_the_origin() {
        use crate::{SurfaceDraw, app::paint::Painter, surface::draw::Command};
        let mut painter = Painter::default();
        let bytes = include_bytes!("../../../../../examples/priv/assets/glui-grid.ttf");
        let collection = &mut painter.shaper.fonts.collection;
        let faces = collection.register_fonts(Blob::new(Arc::new(bytes.as_slice())), None);
        collection.set_generic_families(
            parley::GenericFamily::Monospace,
            std::iter::once(faces[0].0),
        );
        let mut text = painter.surface_text(2.);
        let mut draw = SurfaceDraw::builder(1);
        draw.monospace_run(&mut text, Point::ORIGIN, "0000\n0", 25., Color::BLACK)
            .unwrap();
        let frame = draw.finish().unwrap();
        let Command::Text(list) = &frame.commands[0] else {
            panic!("expected text")
        };
        let first = list.glyphs.first().unwrap();
        let last = list.glyphs.last().unwrap();
        assert!(last.y > first.y);
        assert_eq!((first.x, last.x), (0., 0.));
        assert_eq!(list.runs[0].font_size, 25.);
    }

    #[test]
    fn explicitly_selected_bundled_font_supplies_the_glyphs() {
        let bytes = include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../examples/priv/assets/glui-grid.ttf"
        ));
        let resources = ProjectResources::empty();
        resources.replace([("test-grid.ttf".into(), bytes.to_vec())].into(), None);
        let mut shaper = Shaper::new(resources);
        shaper.shape(
            &mut Layout::default(),
            "ASCII",
            TextStyle::default(),
            1.,
            None,
            &[],
        );
        assert!(!shaper.ascii_families.is_empty());
        let style = TextStyle {
            font: shaper.font("asset:test-grid.ttf"),
            locale: Some(parley::Language::parse("en").unwrap()),
            ..Default::default()
        };
        let mut layout = Layout::default();
        shaper.shape(&mut layout, "COAST / 046", style, 1.0, None, &[]);
        assert!(shaper.ascii_families.is_empty());
        layout.break_all_lines(None);
        let run = layout.lines().flat_map(|line| line.runs()).next().unwrap();
        assert_eq!(run.font().data.data(), bytes);
    }

    #[test]
    fn stem_darkening_weights_dark_ui_ink_tapers_on_display_and_keeps_synthetic_bold() {
        let dark = Color::from_rgb8(10, 10, 10);
        let light = Color::from_rgb8(250, 250, 250);
        let ui = glyph_embolden(24.5, dark, false);
        assert!(ui.x > 0.1 && ui.x <= 0.18 && ui.y > 0.0 && ui.y < ui.x);
        assert_eq!(glyph_embolden(48.0, dark, false), Vec2::ZERO);
        assert_eq!(glyph_embolden(24.5, light, false), Vec2::ZERO);
        let synth = glyph_embolden(24.0, light, true);
        assert!(synth.x > 0.4 && synth.y > 0.2);
    }
}
