use crate::resources::ProjectResources;
use crate::time::Instant;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
};

use anyrender::{AntiAliasing, Scene as PaintFragment};
use kurbo::{Affine, Rect, Vec2};
use parley::Layout;
use peniko::Color;
use unicode_segmentation::UnicodeSegmentation;

use super::animation::{AnimationRuntime, FrameTime, Presented};
use super::style::{InheritedKey, Resolved};
use super::{FastMap, Kind, Node, NodeId, Scene};

mod assets;
mod decorations;
mod hit;
mod layout;
pub mod list;
#[cfg(test)]
pub use layout::{AnchorDiagnostic, AnchorFailure};
#[cfg(any(test, feature = "test-support"))]
pub mod fixtures;
#[cfg(test)]
mod reload;
mod render;
pub mod shape;
pub use shape::{BoxShape, CornerShape};
mod store;
pub(crate) mod surface;
#[cfg(test)]
mod tests;
mod text;

use assets::{Asset, AssetCache, AssetSlot};
pub use hit::ScrollbarHit;
use layout::{content_rect, content_rect_parts, positive};
use store::{PaintedNodes, Slot};
pub use text::validate_spans;
use text::{CachedLabel, Shaper, TextBlock, caret_rect, frame};

#[derive(Default)]
pub enum Label {
    #[default]
    None,
    Compact(Rc<CachedLabel>),
    Realized(Box<TextBlock>),
}

const AA: AntiAliasing = AntiAliasing::Enabled;

struct AnchorState {
    spec: (super::events::Anchor, super::events::Placement),
    width: super::events::AnchorWidth,
    max_available_height: bool,
    constrained: bool,
    natural_height: Option<f32>,
}

pub(super) struct PaintedNode {
    flex: Rc<taffy::Style>,
    solver: layout::SolverState,
    child_start: u32,
    child_len: u32,
    moved_or_new: bool,
    subtree_changed: bool,
    parent: Option<NodeId>,
    parent_changed: bool,
    keyed_container: bool,
    same_parent: bool,
    depth: u16,
    index: usize,
    subtree_end: usize,
    kind: Option<Kind>,
    rect: Rect,
    location: Vec2,
    // Conservative subtree bounds in the parent's unscrolled coordinates.
    subtree_bounds: Cell<Rect>,
    // Local ink, never used for pointer or scroll geometry.
    paint_bounds: Cell<Rect>,
    transform: Affine,
    motion_hint: list::MotionHint,
    inverse: Affine,
    visual_rect: Rect,
    clip: Rect,
    clip_parent: Option<NodeId>,
    clips: bool,
    scroll_enabled: bool,
    scroll: Vec2,
    scroll_min: Vec2,
    scroll_max: Vec2,
    style: Rc<Resolved>,
    inherited_key: InheritedKey,
    stacking: bool,
    popup: bool,
    anchor_attr: Option<Box<AnchorState>>,
    anchor_backdrop: bool,
    states: u8,
    state_mask: u8,
    inherited_changed: bool,
    disabled: bool,
    blocked: bool,
    inert: bool,
    outside_modal: bool,
    interactive: bool,
    selectable: bool,
    label: Label,
    wrap: bool,
    multiline: bool,
    asset: Option<Rc<AssetSlot>>,
    asset_completed: bool,
    fragment: RefCell<Option<(bool, u32, PaintFragment)>>,
    dirty: bool,
    content_dirty: bool,
}

impl PaintedNode {
    fn new() -> Self {
        thread_local! {
            static DEFAULT_FLEX: Rc<taffy::Style> = Rc::default();
            static DEFAULT_STYLE: (Rc<Resolved>, InheritedKey) = Resolved::default().shared();
        }
        let (style, inherited_key) = DEFAULT_STYLE.with(Clone::clone);
        Self {
            flex: DEFAULT_FLEX.with(Clone::clone),
            solver: layout::SolverState::default(),
            child_start: 0,
            child_len: 0,
            moved_or_new: true,
            subtree_changed: true,
            parent: None,
            parent_changed: false,
            keyed_container: false,
            same_parent: false,
            depth: 0,
            index: 0,
            subtree_end: 0,
            kind: None,
            rect: Rect::ZERO,
            location: Vec2::ZERO,
            subtree_bounds: Cell::new(Rect::ZERO),
            paint_bounds: Cell::new(Rect::ZERO),
            transform: Affine::IDENTITY,
            motion_hint: list::MotionHint::Static,
            inverse: Affine::IDENTITY,
            visual_rect: Rect::ZERO,
            clip: Rect::ZERO,
            clip_parent: None,
            clips: false,
            scroll_enabled: false,
            scroll: Vec2::ZERO,
            scroll_min: Vec2::ZERO,
            scroll_max: Vec2::ZERO,
            style,
            inherited_key,
            stacking: false,
            popup: false,
            anchor_attr: None,
            anchor_backdrop: false,
            states: 0,
            state_mask: 0,
            inherited_changed: false,
            disabled: false,
            blocked: false,
            inert: false,
            outside_modal: false,
            interactive: false,
            selectable: false,
            label: Label::None,
            wrap: false,
            multiline: false,
            asset: None,
            asset_completed: false,
            fragment: RefCell::new(None),
            dirty: true,
            content_dirty: true,
        }
    }

    fn local_paint_bounds(&self, scale: f64) -> Rect {
        let mut bounds = self.rect;
        for shadow in self.style.shadows.iter().filter(|s| !s.inset) {
            let pad = (shadow.spread.abs() + 2.0 * shadow.blur) * scale;
            bounds = bounds.union(self.rect.inflate(pad, pad) + shadow.offset * scale);
        }
        if let Some(ring) = self.style.ring.filter(|r| !r.inset) {
            let pad = (ring.width + ring.offset) * scale + 1.0;
            bounds = bounds.union(self.rect.inflate(pad, pad));
        }
        bounds
    }

    fn clamp_scroll(&mut self) {
        self.scroll.x = self.scroll.x.clamp(self.scroll_min.x, self.scroll_max.x);
        self.scroll.y = self.scroll.y.clamp(self.scroll_min.y, self.scroll_max.y);
    }

    fn scroll_by(&mut self, delta: Vec2) -> bool {
        if !self.scroll_enabled {
            return false;
        }
        let previous = self.scroll;
        self.scroll += delta;
        self.clamp_scroll();
        self.scroll != previous
    }
}

struct Preedit {
    id: NodeId,
    text: String,
    cursor: Option<usize>,
    label: Layout<Option<Color>>,
    combined: String,
    offset: Vec2,
    caret: Option<Rect>,
}

struct Diagnostic {
    text: String,
    layout: Layout<Option<Color>>,
    viewport: Option<((u32, u32), f64)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Interaction {
    hovered: Option<NodeId>,
    focused: Option<NodeId>,
    focus_visible: bool,
    active: Option<NodeId>,
}

impl Default for Interaction {
    fn default() -> Self {
        Self {
            hovered: None,
            focused: None,
            focus_visible: true,
            active: None,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub struct DragGhost {
    pub source: NodeId,
    pub position: kurbo::Point,
    pub origin: Vec2,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct NodeRef {
    id: NodeId,
    slot: Slot,
}

pub struct Painter {
    pub(crate) animations: AnimationRuntime,
    bounds_updates: Vec<usize>,
    shaper: Shaper,
    child_slots: Vec<Slot>,
    next_child_slots: Vec<Slot>,
    nodes: PaintedNodes,
    obsolete: Vec<NodeId>,
    styles: layout::StyleCache,
    // Rebuilt together after sync_tree finishes moving nodes. Separate
    // arrays avoid padding each slot to the alignment of a NodeId.
    order: Vec<NodeId>,
    order_slots: Vec<Slot>,
    // Preorder display list, shared by painting and reverse-order hit testing.
    visible: Vec<NodeRef>,
    pub projection: u64,
    pub drag_ghost: Option<DragGhost>,
    modal: Option<usize>,
    anchors: layout::Anchors,
    constrained: Vec<NodeId>,
    anchor_reflow: bool,
    #[cfg(any(test, feature = "test-support"))]
    pub layout_runs: usize,
    layers: Vec<Slot>,
    assets: AssetCache,
    resources: Arc<ProjectResources>,
    resource_generation: Option<u64>,
    viewport: Option<((u32, u32), f64)>,
    bounds: Rect,
    structure_dirty: bool,
    #[cfg(test)]
    refresh_visits: usize,
    refresh_all: bool,
    invalidated: Vec<usize>,
    // Sparse by stable ID so reordering the scene doesn't move breakpoints.
    responsive: FastMap<NodeId, std::ops::RangeInclusive<f64>>,
    editor_dirty: bool,
    interaction: Interaction,
    styled_interaction: Interaction,
    pub scrollbar_highlight: Option<(NodeId, bool)>,
    system_dark: bool,
    system_high_contrast: bool,
    pub system_locale: String,
    system_style_changed: bool,
    selection: Option<(NodeId, usize, usize)>,
    multi_selection: Vec<(NodeId, usize, usize)>,
    preedit: Option<Preedit>,
    diagnostic: Option<Diagnostic>,
}

impl Default for Painter {
    fn default() -> Self {
        Self::new(ProjectResources::empty())
    }
}

impl Painter {
    pub fn new(resources: Arc<ProjectResources>) -> Self {
        Self {
            animations: AnimationRuntime::default(),
            bounds_updates: Vec::new(),
            shaper: Shaper::new(Arc::clone(&resources)),
            child_slots: Vec::new(),
            next_child_slots: Vec::new(),
            nodes: PaintedNodes::default(),
            obsolete: Vec::new(),
            styles: layout::StyleCache::default(),
            order: Vec::new(),
            order_slots: Vec::new(),
            visible: Vec::new(),
            projection: 0,
            drag_ghost: None,
            modal: None,
            anchors: layout::Anchors::default(),
            constrained: Vec::new(),
            anchor_reflow: false,
            #[cfg(any(test, feature = "test-support"))]
            layout_runs: 0,
            layers: Vec::new(),
            assets: AssetCache::new(Arc::clone(&resources)),
            resources,
            resource_generation: None,
            viewport: None,
            bounds: Rect::ZERO,
            structure_dirty: false,
            #[cfg(test)]
            refresh_visits: 0,
            refresh_all: false,
            invalidated: Vec::new(),
            responsive: FastMap::default(),
            editor_dirty: false,
            interaction: Interaction::default(),
            styled_interaction: Interaction::default(),
            scrollbar_highlight: None,
            system_dark: false,
            system_high_contrast: false,
            system_locale: String::new(),
            system_style_changed: false,
            selection: None,
            multi_selection: Vec::new(),
            preedit: None,
            diagnostic: None,
        }
    }
}

impl Painter {
    pub fn profile(&self) -> &super::FrameProfile {
        &self.shaper.profile
    }

    pub fn set_profile(&mut self, profile: super::FrameProfile) {
        self.shaper.profile = profile;
    }

    pub fn invalidate(&mut self, id: NodeId) {
        self.mark_changed(id, true);
    }

    pub fn mark_changed(&mut self, id: NodeId, content_changed: bool) {
        if let Some(item) = self.nodes.get_mut(&id) {
            if !item.dirty {
                self.invalidated.push(item.index);
                item.dirty = true;
                *item.fragment.get_mut() = None;
            }
            item.content_dirty |= content_changed;
        }
    }

    pub fn clear_blocked(&mut self, scene: &Scene) {
        let enabled = |id: &NodeId| !scene.blocked(*id);
        self.interaction.focused = self.interaction.focused.filter(enabled);
        self.interaction.hovered = self.interaction.hovered.filter(enabled);
        self.interaction.active = self.interaction.active.filter(enabled);
        self.selection = self.selection.filter(|(id, ..)| enabled(id));
        self.multi_selection.retain(|(id, ..)| enabled(id));
        if self.preedit.as_ref().is_some_and(|p| !enabled(&p.id)) {
            self.clear_preedit();
        }
    }

    pub fn structure_changed(&mut self, scene: &Scene) {
        // sync_tree drops unmounted PaintedNodes (including scroll offsets)
        // on the next layout. Input can consult composition before that pass.
        let live = |id: &NodeId| scene.index.contains_key(id);
        self.selection = self.selection.filter(|(id, ..)| live(id));
        self.multi_selection.retain(|(id, ..)| live(id));
        self.scrollbar_highlight = self.scrollbar_highlight.filter(|(id, _)| live(id));
        self.interaction.focused = self.interaction.focused.filter(live);
        self.interaction.hovered = self.interaction.hovered.filter(live);
        self.interaction.active = self.interaction.active.filter(live);
        if self.preedit.as_ref().is_some_and(|p| !live(&p.id)) {
            self.clear_preedit();
        }
        self.structure_dirty = true;
    }

    /// Whether toggling hover may change this node or its descendants in the
    /// prepared viewport. Call after preparing for the current scene and size.
    /// Pointer effects and the pressed overlay are handled by the caller.
    pub fn hover_affects_paint(&self, id: NodeId) -> bool {
        self.structure_dirty
            || self.refresh_all
            || !self.invalidated.is_empty()
            || self.viewport.is_none()
            || self.interaction != self.styled_interaction
            || self.resource_generation != Some(self.resources.generation())
            || self.nodes.get(&id).is_none_or(|item| {
                !item.blocked && item.state_mask & glui_bytecode::StyleRule::HOVER != 0
            })
    }

    pub fn set_hover(&mut self, id: Option<NodeId>) {
        self.interaction.hovered = id;
    }

    pub fn set_focus(&mut self, id: Option<NodeId>) {
        if self.interaction.focused != id {
            if let Some(item) = self
                .interaction
                .focused
                .and_then(|id| self.nodes.get_mut(&id))
                && let Label::Realized(label) = &mut item.label
            {
                let scale = self.viewport.map_or(1.0, |(_, scale)| scale);
                let content = content_rect_parts(item.rect, &item.style, scale);
                if !item.multiline {
                    label.offset = frame(
                        label.visible(),
                        content,
                        item.style.text,
                        item.wrap,
                        false,
                        None,
                    );
                }
                label.caret = None;
            }
            self.interaction.focused = id;
            self.editor_dirty = true;
        }
    }

    pub fn set_focus_visible(&mut self, visible: bool) {
        self.interaction.focus_visible = visible;
    }

    fn press_affects_paint(&self, node: &Node) -> bool {
        node.press_overlay()
            || self
                .nodes
                .get(&node.id)
                .is_some_and(|item| item.state_mask & glui_bytecode::StyleRule::ACTIVE != 0)
    }

    pub fn set_pressed(&mut self, scene: &Scene, pressed: Option<NodeId>) -> Option<NodeId> {
        self.interaction.active = pressed.filter(|&id| {
            scene
                .node(id)
                .is_some_and(|node| self.press_affects_paint(node))
                && !scene.blocked(id)
                && !self.is_overlay_hidden(id)
        });
        self.interaction.active
    }

    pub fn set_system_dark(&mut self, dark: bool) {
        if self.system_dark != dark {
            self.system_dark = dark;
            self.system_style_changed = true;
            self.refresh_all = true;
        }
    }

    pub fn set_system_high_contrast(&mut self, high: bool) {
        if self.system_high_contrast != high {
            self.system_high_contrast = high;
            self.system_style_changed = true;
            self.refresh_all = true;
        }
    }

    pub fn set_system_locale(&mut self, locale: &str) {
        if self.system_locale != locale {
            locale.clone_into(&mut self.system_locale);
            self.system_style_changed = true;
            self.refresh_all = true;
        }
    }

    pub fn set_diagnostic(&mut self, text: Option<String>) {
        if self.diagnostic.as_ref().map(|item| &item.text) != text.as_ref() {
            self.diagnostic = text.map(|text| Diagnostic {
                text,
                layout: Layout::default(),
                viewport: None,
            });
        }
    }

    pub fn set_selection(&mut self, id: NodeId, anchor: usize, caret: usize) {
        let selection = Some((id, anchor, caret));
        if self.selection != selection || !self.multi_selection.is_empty() {
            self.selection = selection;
            self.multi_selection.clear();
            self.editor_dirty = true;
        }
    }

    pub fn set_multi_selection(&mut self, ranges: Vec<(NodeId, usize, usize)>) {
        if self.multi_selection != ranges || self.selection.is_some() {
            self.selection = None;
            self.multi_selection = ranges;
            self.editor_dirty = true;
        }
    }

    pub fn clear_multi_selection(&mut self) {
        if !self.multi_selection.is_empty() {
            self.multi_selection.clear();
            self.editor_dirty = true;
        }
    }

    pub(super) fn selection_range(&self, id: NodeId, focused: bool) -> Option<(usize, usize)> {
        if !self.multi_selection.is_empty() {
            if self.interaction.focused.is_none() {
                return None;
            }
            return self
                .multi_selection
                .iter()
                .find(|s| s.0 == id)
                .and_then(|&(_, a, c)| (a != c).then_some((a, c)));
        }
        focused
            .then_some(())
            .and_then(|_| self.selection.filter(|s| s.0 == id && s.1 != s.2))
            .map(|(_, a, c)| (a, c))
    }

    pub fn set_preedit(&mut self, id: NodeId, text: String, cursor: Option<usize>) {
        if text.is_empty() {
            self.clear_preedit();
            return;
        }
        if let Some(preedit) = self.preedit.as_mut().filter(|preedit| preedit.id == id) {
            preedit.text = text;
            preedit.cursor = cursor;
        } else {
            self.preedit = Some(Preedit {
                id,
                text,
                cursor,
                label: Layout::default(),
                combined: String::new(),
                offset: Vec2::ZERO,
                caret: None,
            });
        }
        self.editor_dirty = true;
    }

    pub fn is_composing(&self) -> bool {
        self.preedit.is_some()
    }

    pub fn clear_preedit(&mut self) -> bool {
        let was_composing = self.preedit.take().is_some();
        self.editor_dirty |= was_composing;
        was_composing
    }

    pub fn poll_assets(&mut self) -> bool {
        let updated = self.assets.poll();
        self.refresh_all |= updated;
        updated
    }

    pub fn asset_deadline(&self) -> Option<Instant> {
        self.assets.deadline()
    }

    pub(super) fn font_epoch(&self) -> u64 {
        self.shaper.font_epoch
    }

    pub(super) fn inherit_fonts(&mut self, source: &Self) {
        self.register_fonts(source.shaper.site_fonts.iter().cloned());
    }

    pub(crate) fn register_fonts(
        &mut self,
        blobs: impl IntoIterator<Item = peniko::Blob<u8>>,
    ) -> usize {
        let count = self.shaper.register_fonts(blobs);
        if count != 0 {
            self.invalidate_fonts(false);
        }
        count
    }

    fn invalidate_fonts(&mut self, bundle_changed: bool) {
        if bundle_changed {
            self.assets.clear();
        }
        if !self.shaper.site_fonts.is_empty() {
            self.assets.refresh_fonts(&self.shaper.site_fonts);
        }
        self.refresh_all = true;
        self.editor_dirty = true;
        for item in self.nodes.values_mut() {
            if bundle_changed || item.asset.as_ref().is_some_and(|slot| slot.is_svg()) {
                item.asset = None;
            }
            item.dirty = true;
            item.content_dirty = true;
            item.label = Label::None;
            item.fragment.get_mut().take();
        }
        if let Some(diagnostic) = &mut self.diagnostic {
            diagnostic.viewport = None;
        }
    }

    pub(super) fn advance(&mut self, time: FrameTime) {
        self.animations.advance(time, &self.shaper.profile);
    }

    pub(super) fn set_reduced_motion(&mut self, reduced: bool) {
        if self.animations.reduced() == reduced {
            return;
        }
        self.animations.set_reduced(reduced, &self.shaper.profile);
        if !reduced {
            for (&id, item) in self.nodes.iter() {
                if matches!(
                    item.style
                        .motion
                        .as_ref()
                        .and_then(|m| m.animation.as_ref()),
                    Some((_, glui_bytecode::PlaybackSpec::DecorativeLoop))
                ) {
                    self.animations
                        .attach_clip(id, &item.style, &self.shaper.profile);
                }
            }
        }
        if !self.animations.needs_layout() {
            self.apply_presentation();
        }
    }

    fn presented<'a>(&'a self, item: &'a PaintedNode) -> Presented<'a> {
        self.animations
            .presented(self.order[item.index], &item.style)
    }

    pub fn prepare(&mut self, scene: &Scene, size: (u32, u32), scale: f64) {
        let _prep = self.profile().enter(super::Stage::PaintPrep);
        let generation = self.resources.generation();
        if self.resource_generation != Some(generation) {
            self.resource_generation = Some(generation);
            self.shaper.refresh_resources();
            self.invalidate_fonts(true);
        }
        if self.structure_dirty
            || self.refresh_all
            || !self.invalidated.is_empty()
            || self.viewport != Some((size, scale))
            || self.interaction != self.styled_interaction
            || self.animations.needs_layout()
        {
            let _layout = self.profile().enter(super::Stage::Layout);
            self.layout(scene, size, scale);
        }
        if self.anchor_reflow {
            self.update_visible(Some(scene));
        }
        self.apply_presentation();
        if let Some(ghost) = self.drag_ghost
            && let Some(source) = self.nodes.get(&ghost.source)
            && !positive(source.clip)
        {
            let slot = self.order_slots[source.index];
            self.nodes[slot].motion_hint = self.projected_motion(source);
        }
        if std::mem::take(&mut self.editor_dirty) {
            self.prepare_editor(scene, scale);
        }
    }

    fn prepare_editor(&mut self, scene: &Scene, scale: f64) {
        let Some(id) = self.interaction.focused else {
            return;
        };
        let Some(node) = scene.node(id) else { return };
        let item = self.nodes.get_mut(&id).unwrap();
        if node.kind != Kind::Input {
            item.fit_label(&mut self.shaper, scale);
            return;
        }
        let content = content_rect(item, scale);
        let Label::Realized(label) = &mut item.label else {
            return;
        };
        let size = item.style.text.size;
        let style = item.style.text;
        let multiline = node.attrs.mode == "multiline";
        let (anchor, caret) = self
            .selection
            .filter(|sel| sel.0 == id)
            .map_or((node.text.len(), node.text.len()), |(_, a, c)| (a, c));
        let caret_rect = caret_rect(
            label.layout(),
            label.to_shaped(caret),
            scale,
            size,
            label.placeholder,
        );
        label.offset = frame(
            label.layout(),
            content,
            style,
            item.wrap,
            multiline,
            (!multiline).then_some(caret_rect),
        );
        if multiline {
            label.position_multiline(content, caret, caret_rect);
        }
        label.caret = Some(caret_rect + label.offset);

        if let Some(preedit) = self.preedit.as_mut().filter(|preedit| preedit.id == id) {
            let start = clamp_byte(&node.text, anchor.min(caret));
            let end = clamp_byte(&node.text, anchor.max(caret));
            let relative_cursor =
                clamp_byte(&preedit.text, preedit.cursor.unwrap_or(preedit.text.len()));
            let before = &node.text[..start];
            let after = &node.text[end..];
            preedit.combined.clear();
            let (value, underline, caret) = if node.attrs.mode == "password" {
                let mut write_mask = |part: &str| {
                    for _ in part.graphemes(true) {
                        preedit.combined.push('•');
                    }
                    preedit.combined.len()
                };
                let start = write_mask(before);
                let end = write_mask(&preedit.text);
                write_mask(after);
                (
                    &preedit.combined,
                    start..end,
                    start
                        + preedit.text[..relative_cursor].graphemes(true).count() * '•'.len_utf8(),
                )
            } else {
                preedit.combined.push_str(before);
                preedit.combined.push_str(&preedit.text);
                preedit.combined.push_str(after);
                (
                    &preedit.combined,
                    start..start + preedit.text.len(),
                    start + relative_cursor,
                )
            };
            self.shaper.shape(
                &mut preedit.label,
                value,
                style,
                scale as f32,
                Some(underline),
                &[],
            );
            preedit
                .label
                .break_all_lines(item.wrap.then_some(content.width() as f32));
            let caret = self::text::caret_rect(&preedit.label, caret, scale, size, false);
            preedit.offset = frame(
                &preedit.label,
                content,
                style,
                item.wrap,
                multiline,
                Some(caret),
            );
            preedit.caret = Some(caret + preedit.offset);
        }
    }

    pub fn has_raster(&self, id: NodeId) -> bool {
        self.nodes
            .get(&id)
            .and_then(|item| item.asset.as_ref()?.ready())
            .is_some_and(|asset| matches!(*asset, Asset::Raster(..)))
    }

    /// Visible world bounds, in physical pixels relative to the window surface.
    pub fn bounds_for(&self, id: NodeId) -> Option<Rect> {
        self.visible_rect(id)
    }

    pub fn describe(&self, id: NodeId) -> String {
        self.nodes
            .get(&id)
            .map_or_else(String::new, |node| node.style.describe())
    }
}

fn clamp_byte(text: &str, index: usize) -> usize {
    let mut byte = index.min(text.len());
    while !text.is_char_boundary(byte) {
        byte -= 1;
    }
    byte
}

pub fn focusable(node: &Node) -> bool {
    !node.attrs.disabled
        && (node.attrs.surface().is_some_and(|d| d.focusable.get())
            || node.click.is_some()
            || node.supports_selection()
            || !node.attrs.handlers.is_empty())
}

struct ValueForText<'a> {
    value: &'a str,
    placeholder: bool,
    password: bool,
}

impl<'a> ValueForText<'a> {
    fn new(node: &'a Node, actual_asset: bool) -> Option<Self> {
        if node.kind == Kind::Input {
            let placeholder = node.text.is_empty() && !node.placeholder.is_empty();
            return Some(Self {
                value: if placeholder {
                    &node.placeholder
                } else {
                    &node.text
                },
                placeholder,
                password: node.attrs.mode == "password",
            });
        }
        if actual_asset && node.text.is_empty() {
            return None;
        }
        let glyph = node
            .attrs
            .image
            .strip_prefix("icon:")
            .filter(|_| !actual_asset);
        glyph
            .or_else(|| {
                (!actual_asset && !node.attrs.image.is_empty() && !node.attrs.label.is_empty())
                    .then_some(node.attrs.label.as_str())
            })
            .or_else(|| {
                matches!(node.kind, Kind::Text | Kind::Button).then_some(node.text.as_str())
            })
            .map(|value| Self {
                value,
                placeholder: false,
                password: false,
            })
    }
}

fn contrast_ink(surface: Color) -> Color {
    if surface.split().0.relative_luminance() > 0.179 {
        Color::BLACK
    } else {
        Color::WHITE
    }
}

fn contrast(a: Color, b: Color) -> f32 {
    let a = super::style::composite(a, b).split().0.relative_luminance();
    let b = b.split().0.relative_luminance();
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}
