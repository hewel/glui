use std::{cell::RefCell, collections::HashMap, rc::Rc, time::Instant};

use anyrender::{AntiAliasing, PaintScene, Scene as PaintFragment};
use kurbo::{Affine, Point, Rect, Vec2};
use parley::Layout;
use peniko::{BlendMode, Color, Fill};
use taffy::prelude::{NodeId as TaffyId, TaffyTree};
use unicode_segmentation::UnicodeSegmentation;

use super::style::{Resolved, TextAlign, TextStyle, TextWrap};
use super::{Kind, Node, NodeId, Scene};

mod assets;
mod decorations;
mod layout;
mod text;

use assets::{Asset, AssetCache, AssetSlot};
use layout::{content_rect, content_rect_parts, hit_shape, positive};
use text::{Shaper, TextBlock, caret_rect, draw_label, draw_selection, frame};

const AA: AntiAliasing = AntiAliasing::Enabled;

struct PaintedNode {
    taffy: TaffyId,
    children: Vec<TaffyId>,
    parent: Option<NodeId>,
    parent_changed: bool,
    depth: usize,
    index: usize,
    subtree_end: usize,
    kind: Option<Kind>,
    rect: Rect,
    location: Vec2,
    // Conservative subtree bounds in the parent's unscrolled coordinates.
    subtree_bounds: Rect,
    // Local ink, never used for pointer or scroll geometry.
    paint_bounds: Rect,
    transform: Affine,
    inverse: Affine,
    visual_rect: Rect,
    clip: Rect,
    clip_parent: Option<NodeId>,
    clips: bool,
    scroll_enabled: bool,
    scroll: Vec2,
    scroll_min: Vec2,
    scroll_max: Vec2,
    style: Resolved,
    stacking: bool,
    popup: bool,
    states: u8,
    state_mask: u8,
    inherited_changed: bool,
    disabled: bool,
    blocked: bool,
    interactive: bool,
    label: Option<Box<TextBlock>>,
    wrap: bool,
    multiline: bool,
    asset: Option<Rc<AssetSlot>>,
    asset_completed: bool,
    fragment: RefCell<Option<(bool, u32, PaintFragment)>>,
    dirty: bool,
    content_dirty: bool,
    seen: bool,
}

impl PaintedNode {
    fn new(taffy: TaffyId) -> Self {
        Self {
            taffy,
            children: Vec::new(),
            parent: None,
            parent_changed: false,
            depth: 0,
            index: 0,
            subtree_end: 0,
            kind: None,
            rect: Rect::ZERO,
            location: Vec2::ZERO,
            subtree_bounds: Rect::ZERO,
            paint_bounds: Rect::ZERO,
            transform: Affine::IDENTITY,
            inverse: Affine::IDENTITY,
            visual_rect: Rect::ZERO,
            clip: Rect::ZERO,
            clip_parent: None,
            clips: false,
            scroll_enabled: false,
            scroll: Vec2::ZERO,
            scroll_min: Vec2::ZERO,
            scroll_max: Vec2::ZERO,
            style: Resolved::default(),
            stacking: false,
            popup: false,
            states: 0,
            state_mask: 0,
            inherited_changed: false,
            disabled: false,
            blocked: false,
            interactive: false,
            label: None,
            wrap: false,
            multiline: false,
            asset: None,
            asset_completed: false,
            fragment: RefCell::new(None),
            dirty: true,
            content_dirty: true,
            seen: false,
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
    label: Layout<()>,
    combined: String,
    offset: Vec2,
    caret: Option<Rect>,
}

struct Diagnostic {
    text: String,
    layout: Layout<()>,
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

#[derive(Clone, Copy)]
pub(super) struct ScrollbarHit {
    pub node: NodeId,
    pub vertical: bool,
    pub on_thumb: bool,
    pub grab_offset: f64,
}

pub(crate) struct Painter {
    shaper: Shaper,
    tree: TaffyTree<NodeId>,
    nodes: HashMap<NodeId, PaintedNode>,
    order: Vec<NodeId>,
    // Preorder display list, shared by painting and reverse-order hit testing.
    visible: Vec<NodeId>,
    layers: Vec<(usize, NodeId)>,
    assets: AssetCache,
    resource_generation: Option<u64>,
    viewport: Option<((u32, u32), f64)>,
    bounds: Rect,
    structure_dirty: bool,
    refresh_all: bool,
    invalidated: Vec<usize>,
    editor_dirty: bool,
    interaction: Interaction,
    styled_interaction: Interaction,
    pub(super) scrollbar_highlight: Option<(NodeId, bool)>,
    system_dark: bool,
    resolved_dark: bool,
    selection: Option<(NodeId, usize, usize)>,
    preedit: Option<Preedit>,
    diagnostic: Option<Diagnostic>,
}

impl Default for Painter {
    fn default() -> Self {
        Self {
            shaper: Shaper::default(),
            tree: TaffyTree::new(),
            nodes: HashMap::new(),
            order: Vec::new(),
            visible: Vec::new(),
            layers: Vec::new(),
            assets: AssetCache::default(),
            resource_generation: None,
            viewport: None,
            bounds: Rect::ZERO,
            structure_dirty: false,
            refresh_all: false,
            invalidated: Vec::new(),
            editor_dirty: false,
            interaction: Interaction::default(),
            styled_interaction: Interaction::default(),
            scrollbar_highlight: None,
            system_dark: false,
            resolved_dark: false,
            selection: None,
            preedit: None,
            diagnostic: None,
        }
    }
}

impl Painter {
    pub(crate) fn invalidate(&mut self, id: NodeId) {
        self.mark_changed(id, true);
    }

    pub(super) fn mark_changed(&mut self, id: NodeId, content_changed: bool) {
        if let Some(item) = self.nodes.get_mut(&id) {
            if !item.dirty {
                self.invalidated.push(item.index);
                item.dirty = true;
            }
            item.content_dirty |= content_changed;
        }
    }

    pub(crate) fn structure_changed(&mut self) {
        self.structure_dirty = true;
        self.refresh_all = true;
    }

    /// Whether toggling hover may change this node or its descendants in the
    /// prepared viewport. Call after preparing for the current scene and size.
    /// Pointer effects and the pressed overlay are handled by the caller.
    pub(crate) fn hover_affects_paint(&self, id: NodeId) -> bool {
        self.refresh_all
            || !self.invalidated.is_empty()
            || self.viewport.is_none()
            || self.interaction != self.styled_interaction
            || self.resource_generation != Some(crate::resources::generation())
            || self.nodes.get(&id).is_none_or(|item| {
                !item.blocked && item.state_mask & ui_bytecode::StyleRule::HOVER != 0
            })
    }

    pub(super) fn set_hover(&mut self, id: Option<NodeId>) {
        self.interaction.hovered = id;
    }

    pub(super) fn set_focus(&mut self, id: Option<NodeId>) {
        if self.interaction.focused != id {
            if let Some(item) = self
                .interaction
                .focused
                .and_then(|id| self.nodes.get_mut(&id))
                && let Some(label) = &mut item.label
            {
                let scale = self.viewport.map_or(1.0, |(_, scale)| scale);
                let content = content_rect_parts(item.rect, &item.style, scale);
                label.offset = frame(
                    label.visible(),
                    content,
                    item.style.text,
                    item.wrap,
                    item.multiline,
                    None,
                );
                label.caret = None;
            }
            self.interaction.focused = id;
            self.editor_dirty = true;
        }
    }

    pub(super) fn set_focus_visible(&mut self, visible: bool) {
        self.interaction.focus_visible = visible;
    }

    fn press_affects_paint(&self, node: &Node) -> bool {
        node.press_overlay()
            || self
                .nodes
                .get(&node.id)
                .is_some_and(|item| item.state_mask & ui_bytecode::StyleRule::ACTIVE != 0)
    }

    pub(super) fn set_pressed(&mut self, scene: &Scene, pressed: Option<NodeId>) -> Option<NodeId> {
        self.interaction.active = pressed.filter(|&id| {
            scene
                .node(id)
                .is_some_and(|node| self.press_affects_paint(node))
                && !scene.blocked(id)
        });
        self.interaction.active
    }

    pub(super) fn set_system_dark(&mut self, dark: bool) {
        if self.system_dark != dark {
            self.system_dark = dark;
            self.refresh_all = true;
        }
    }

    pub(super) fn set_diagnostic(&mut self, text: Option<String>) {
        if self.diagnostic.as_ref().map(|item| &item.text) != text.as_ref() {
            self.diagnostic = text.map(|text| Diagnostic {
                text,
                layout: Layout::default(),
                viewport: None,
            });
        }
    }

    pub(super) fn set_selection(&mut self, id: NodeId, anchor: usize, caret: usize) {
        let selection = Some((id, anchor, caret));
        if self.selection != selection {
            self.selection = selection;
            self.editor_dirty = true;
        }
    }

    pub(super) fn set_preedit(&mut self, id: NodeId, text: String, cursor: Option<usize>) {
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

    pub(super) fn is_composing(&self) -> bool {
        self.preedit.is_some()
    }

    pub(super) fn clear_preedit(&mut self) -> bool {
        let was_composing = self.preedit.take().is_some();
        self.editor_dirty |= was_composing;
        was_composing
    }

    pub(crate) fn poll_assets(&mut self) -> bool {
        let updated = self.assets.poll();
        self.refresh_all |= updated;
        updated
    }

    pub(crate) fn asset_deadline(&self) -> Option<Instant> {
        self.assets.deadline()
    }

    pub(super) fn prepare(&mut self, scene: &Scene, size: (u32, u32), scale: f64) {
        let generation = crate::resources::generation();
        if self.resource_generation != Some(generation) {
            self.resource_generation = Some(generation);
            self.assets.clear();
            self.shaper.refresh_fonts();
            for item in self.nodes.values_mut() {
                item.asset = None;
                item.dirty = true;
                item.content_dirty = true;
            }
            self.refresh_all = true;
            if let Some(diagnostic) = &mut self.diagnostic {
                diagnostic.viewport = None;
            }
        }
        if self.refresh_all
            || !self.invalidated.is_empty()
            || self.viewport != Some((size, scale))
            || self.interaction != self.styled_interaction
        {
            self.layout(scene, size, scale);
        }
        if std::mem::take(&mut self.editor_dirty) {
            self.prepare_editor(scene, scale);
        }
    }

    fn prepare_editor(&mut self, scene: &Scene, scale: f64) {
        let Some(id) = self.interaction.focused else {
            return;
        };
        let Some(node) = scene.node(id).filter(|node| node.kind == Kind::Input) else {
            return;
        };
        let item = self.nodes.get_mut(&id).unwrap();
        let content = content_rect(item, scale);
        let Some(label) = &mut item.label else {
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
            &label.layout,
            label.to_shaped(caret),
            scale,
            size,
            label.placeholder,
        );
        label.offset = frame(
            &label.layout,
            content,
            style,
            item.wrap,
            multiline,
            Some(caret_rect),
        );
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

    pub(super) fn scroll_at(&mut self, x: f64, y: f64, dy: f64) -> bool {
        self.scroll_at_point(x, y, Vec2::new(0.0, dy))
    }

    pub(super) fn scroll_xy_at(&mut self, x: f64, y: f64, dx: f64, dy: f64) -> bool {
        if dx == 0.0 {
            self.scroll_at(x, y, dy)
        } else {
            self.scroll_at_point(x, y, Vec2::new(dx, dy))
        }
    }

    fn scroll_at_point(&mut self, x: f64, y: f64, delta: Vec2) -> bool {
        let Some(mut id) = self.hit_node(x, y) else {
            return false;
        };
        loop {
            if self.access_scroll_by(id, delta) {
                return true;
            }
            let Some(parent) = self.nodes[&id].parent else {
                return false;
            };
            id = parent;
        }
    }

    pub(crate) fn access_selection(&self, id: NodeId) -> Option<(usize, usize)> {
        self.selection
            .filter(|selected| selected.0 == id)
            .map(|(_, anchor, caret)| (anchor, caret))
    }

    pub(crate) fn access_scroll(&self, id: NodeId) -> Option<(Vec2, Vec2)> {
        let item = self.nodes.get(&id).filter(|item| item.scroll_enabled)?;
        Some((item.scroll, item.scroll_max + item.scroll_min))
    }

    pub(crate) fn access_scroll_by(&mut self, id: NodeId, delta: Vec2) -> bool {
        let Some(item) = self.nodes.get_mut(&id) else {
            return false;
        };
        if !item.scroll_by(delta) {
            return false;
        }
        self.update_visible();
        true
    }

    pub(super) fn reveal(&mut self, id: NodeId) {
        let mut parent = self.nodes.get(&id).and_then(|item| item.parent);
        while let Some(ancestor) = parent {
            let item = &self.nodes[&ancestor];
            parent = item.parent;
            if !item.scroll_enabled {
                continue;
            }
            let target = &self.nodes[&id];
            let rect = (self.world_transform(item).inverse() * self.world_transform(target))
                .transform_rect_bbox(target.rect);
            let reveal = |lo: f64, hi: f64, span: f64| {
                if lo < 0.0 || hi - lo > span {
                    lo
                } else {
                    (hi - span).max(0.0)
                }
            };
            let delta = Vec2::new(
                reveal(rect.x0, rect.x1, item.rect.width()),
                reveal(rect.y0, rect.y1, item.rect.height()),
            );
            self.access_scroll_by(ancestor, delta);
        }
    }

    pub(super) fn has_raster(&self, id: NodeId) -> bool {
        self.nodes
            .get(&id)
            .and_then(|item| item.asset.as_ref()?.ready())
            .is_some_and(|asset| matches!(*asset, Asset::Raster(..)))
    }

    /// Visible world bounds, in physical pixels relative to the window surface.
    pub(crate) fn bounds_for(&self, id: NodeId) -> Option<Rect> {
        self.visible_rect(id)
    }

    pub(crate) fn describe(&self, id: NodeId) -> String {
        self.nodes
            .get(&id)
            .map_or_else(String::new, |node| node.style.describe())
    }

    pub(crate) fn debug_text(
        &mut self,
        target: &mut impl PaintScene,
        text: &str,
        rect: Rect,
        scale: f64,
        ink: Color,
    ) {
        let mut layout = Layout::default();
        self.shaper.shape(
            &mut layout,
            text,
            TextStyle {
                size: 13.0,
                align: TextAlign::Left,
                wrap: TextWrap::Wrap,
                ..TextStyle::default()
            },
            scale as f32,
            None,
        );
        layout.break_all_lines(Some(rect.width() as f32));
        target.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &rect);
        draw_label(
            target,
            &layout,
            Affine::translate(rect.origin().to_vec2()),
            ink,
        );
        target.pop_layer();
    }

    pub(super) fn visible_rect(&self, id: NodeId) -> Option<Rect> {
        let item = self.nodes.get(&id)?;
        let visible = item.visual_rect.intersect(item.clip);
        positive(visible).then_some(visible)
    }

    #[cfg(test)]
    fn rect(&self, id: NodeId) -> Option<Rect> {
        let item = self.nodes.get(&id)?;
        Some(self.world_transform(item).transform_rect_bbox(item.rect))
    }

    pub(super) fn caret_rect(&self, id: NodeId) -> Option<Rect> {
        let item = self.nodes.get(&id)?;
        let label = item.label.as_ref()?;
        let rect = self
            .preedit
            .as_ref()
            .filter(|p| p.id == id)
            .and_then(|p| p.caret)
            .or(label.caret)?;
        let scale = self.viewport?.1;
        let rect = item
            .transform
            .transform_rect_bbox(rect.intersect(content_rect(item, scale)))
            .intersect(item.clip);
        positive(rect).then_some(rect)
    }

    pub(super) fn local_position(&self, id: NodeId, x: f64, y: f64) -> Option<(f64, f64)> {
        let item = self.nodes.get(&id)?;
        let point = self.world_transform(item).inverse() * Point::new(x, y);
        let scale = self.viewport?.1;
        Some((point.x / scale, point.y / scale))
    }

    pub(super) fn text_position(&self, id: NodeId, x: f64, y: f64) -> Option<usize> {
        let item = self
            .nodes
            .get(&id)
            .filter(|item| item.kind == Some(Kind::Input))?;
        Some(
            item.label
                .as_ref()?
                .at_point(self.world_transform(item).inverse() * Point::new(x, y)),
        )
    }

    pub(super) fn vertical_text_position(
        &self,
        id: NodeId,
        byte: usize,
        lines: i32,
    ) -> Option<usize> {
        let item = self
            .nodes
            .get(&id)
            .filter(|item| item.kind == Some(Kind::Input))?;
        Some(item.label.as_ref()?.move_lines(byte, lines))
    }

    pub(super) fn horizontal_text_position(
        &self,
        id: NodeId,
        anchor: usize,
        caret: usize,
        direction: i32,
        word: bool,
        extend: bool,
    ) -> Option<usize> {
        let item = self
            .nodes
            .get(&id)
            .filter(|item| item.kind == Some(Kind::Input))?;
        item.label
            .as_ref()?
            .move_horizontal(anchor, caret, direction, word, extend)
    }

    fn contains(&self, id: NodeId, point: Point) -> bool {
        let item = &self.nodes[&id];
        let scale = self.viewport.map_or(1.0, |(_, scale)| scale);
        if !positive(item.visual_rect)
            || !item.clip.contains(point)
            || !hit_shape(item, point, scale)
        {
            return false;
        }
        let mut cursor = item.clip_parent;
        while let Some(parent) = cursor {
            let item = &self.nodes[&parent];
            if !hit_shape(item, point, scale) {
                return false;
            }
            cursor = item.clip_parent;
        }
        true
    }

    pub(crate) fn hit(&self, x: f64, y: f64) -> Option<NodeId> {
        self.hit_in(true, x, y)
    }

    pub(super) fn hit_node(&self, x: f64, y: f64) -> Option<NodeId> {
        self.hit_in(false, x, y)
    }

    fn hit_in(&self, interactive: bool, x: f64, y: f64) -> Option<NodeId> {
        if !self.bounds.contains((x, y)) {
            return None;
        }
        self.visible.iter().rev().copied().find(|&id| {
            (!interactive || self.nodes[&id].interactive) && self.contains(id, Point::new(x, y))
        })
    }

    pub(super) fn hit_scrollbar(&self, scene: &Scene, x: f64, y: f64) -> Option<ScrollbarHit> {
        let point = Point::new(x, y);
        if !self.bounds.contains(point) {
            return None;
        }
        let (_, scale) = self.viewport?;
        for &node in self.visible.iter().rev() {
            let item = &self.nodes[&node];
            if !item.has_scrollbars() || !self.contains(node, point) || scene.blocked(node) {
                continue;
            }
            let local = item.inverse * point;
            for vertical in [true, false] {
                let Some(bar) = item.scrollbar(vertical, scale, false) else {
                    continue;
                };
                if !bar.hit_strip.contains(local) {
                    continue;
                }
                let top = self.hit_node(x, y)?;
                if !(item.index..item.subtree_end).contains(&self.nodes[&top].index) {
                    break;
                }
                let offset = if bar.vertical {
                    local.y - bar.thumb_rect.y0
                } else {
                    local.x - bar.thumb_rect.x0
                };
                let length = bar.track_len - bar.track_travel;
                let on_thumb = (0.0..length).contains(&offset);
                return Some(ScrollbarHit {
                    node,
                    vertical,
                    on_thumb,
                    grab_offset: if on_thumb { offset } else { length / 2. },
                });
            }
        }
        None
    }

    pub(super) fn drag_scrollbar(&mut self, hit: ScrollbarHit, x: f64, y: f64) {
        let Some(item) = self.nodes.get(&hit.node) else {
            return;
        };
        let scale = self.viewport.unwrap().1;
        let Some(bar) = item.scrollbar(hit.vertical, scale, false) else {
            return;
        };
        let local = item.inverse * Point::new(x, y);
        let axis = if hit.vertical { local.y } else { local.x };
        let start = (axis - hit.grab_offset - bar.track_start).clamp(0., bar.track_travel);
        let target = bar.scroll_min + start / bar.track_travel * (bar.scroll_max - bar.scroll_min);
        let delta = if hit.vertical {
            Vec2::new(0., target - item.scroll.y)
        } else {
            Vec2::new(target - item.scroll.x, 0.)
        };
        self.access_scroll_by(hit.node, delta);
    }

    pub(crate) fn center(&self, id: NodeId) -> (f64, f64) {
        let item = &self.nodes[&id];
        let point = self.world_transform(item) * item.rect.center();
        (point.x, point.y)
    }

    pub(crate) fn paint(
        &mut self,
        scene: &Scene,
        target: &mut impl PaintScene,
        size: (u32, u32),
        scale: f64,
        hovered: Option<NodeId>,
        focused: Option<NodeId>,
        pressed: Option<NodeId>,
    ) {
        self.set_hover(hovered);
        self.set_focus(focused);
        self.interaction.active = pressed;
        self.prepare(scene, size, scale);
        let canvas = self
            .order
            .first()
            .and_then(|id| self.nodes[id].style.canvas);
        let transparent = scene
            .nodes
            .first()
            .is_some_and(|root| root.attrs.transparent);
        if let Some(canvas) = canvas.or((!transparent).then_some(Color::WHITE)) {
            target.fill(
                Fill::NonZero,
                Affine::IDENTITY,
                canvas,
                None,
                &self.bounds,
                AA,
            );
        }
        let mut layers = std::mem::take(&mut self.layers);
        // The render target already clips to the viewport, including damage
        // patches, which only cover a subrectangle of it.
        for id in &self.visible {
            let item = &self.nodes[id];
            let node = &scene.nodes[item.index];
            // A raised popup may follow a deeper sibling's open paint layers.
            while layers.last().is_some_and(|(depth, ancestor)| {
                *depth >= item.depth || (item.popup && self.nodes[ancestor].index > item.index)
            }) {
                self.finish_node(layers.pop().unwrap().1, target, scale);
            }
            if let Some(opacity) = item.style.opacity {
                target.push_layer(
                    Fill::NonZero,
                    BlendMode::default(),
                    opacity,
                    Affine::IDENTITY,
                    &item.clip,
                    None,
                    None,
                );
            }
            let ink = if item.paint_bounds == item.rect {
                item.visual_rect
            } else {
                item.transform.transform_rect_bbox(item.paint_bounds)
            };
            if positive(item.clip.intersect(ink)) {
                self.paint_layer(node, item, target, scale);
            }
            let clip = item.needs_child_clip(scale);
            if clip {
                // A zero-radius RoundedRect still forces an isolated path layer
                // in Vello CPU, including for the full-window root clip.
                // Keep isolation for antialiased edges shared by several draws.
                let shape = item.rect.to_rounded_rect(item.style.radii(scale));
                if shape.radii().as_single_radius() == Some(0.)
                    && item.visual_rect == item.visual_rect.round()
                    && item.transform.as_coeffs()[1] == 0.
                    && item.transform.as_coeffs()[2] == 0.
                {
                    target.push_clip_layer(Fill::NonZero, item.transform, &item.rect);
                } else {
                    target.push_clip_layer(Fill::NonZero, item.transform, &shape);
                }
            }
            if clip
                || item.has_scrollbars()
                || item.style.opacity.is_some()
                || item.style.ring.is_some()
                || (self.interaction.focus_visible && self.interaction.focused == Some(*id))
            {
                layers.push((item.depth, *id));
            }
        }
        while let Some((_, id)) = layers.pop() {
            self.finish_node(id, target, scale);
        }
        self.layers = layers;
        self.paint_diagnostic(target, scale);
    }

    fn paint_layer(
        &self,
        node: &Node,
        item: &PaintedNode,
        target: &mut impl PaintScene,
        scale: f64,
    ) {
        // TextBlock caches its own glyphs. Recording its rectangular content
        // clip as a path would force an isolated layer on CPU replay.
        let cached = node.kind != Kind::Input
            && item.label.is_none()
            && (item.asset.is_some()
                || !node.attrs.canvas.is_empty()
                || !item.style.shadows.is_empty()
                || item.style.gradient.is_some()
                || item.style.border != [0.0; 4]
                || item.style.opacity.is_some());
        if !cached {
            self.paint_node(node, item, target, scale, item.transform);
            return;
        }
        let active = self.interaction.active == Some(node.id);
        let mut layer = item.fragment.borrow_mut();
        // A higher-resolution SVG replaces its pixels, not its layout.
        let revision = item.asset.as_ref().map_or(0, |slot| slot.revision.get());
        let (old_active, old_revision, fragment) =
            layer.get_or_insert_with(|| (active, revision, PaintFragment::new()));
        if *old_active != active || *old_revision != revision || fragment.commands.is_empty() {
            *old_active = active;
            *old_revision = revision;
            fragment.reset();
            self.paint_node(node, item, fragment, scale, Affine::IDENTITY);
        }
        fragment.replay(target, item.transform);
    }

    fn paint_node(
        &self,
        node: &Node,
        item: &PaintedNode,
        target: &mut impl PaintScene,
        scale: f64,
        transform: Affine,
    ) {
        let style = &item.style;
        let rect = item.rect;
        let shape = rect.to_rounded_rect(style.radii(scale));
        let ink = style.ink.unwrap_or_else(|| contrast_ink(style.surface()));
        decorations::background(target, shape, style, transform, scale);
        if self.interaction.active == Some(node.id)
            && !item.blocked
            && !style.active_rule
            && node.press_overlay()
        {
            target.fill(
                Fill::NonZero,
                transform,
                contrast_ink(style.surface()).with_alpha(0.12),
                None,
                &shape,
                AA,
            );
        }
        if style.border != [0.0; 4] {
            decorations::border(target, shape, style, transform, scale);
        }
        let content = content_rect(item, scale);
        if positive(content) {
            if !node.attrs.canvas.is_empty() {
                target.push_clip_layer(Fill::NonZero, transform, &shape);
                super::canvas::draw(target, &node.attrs.canvas, content, transform, scale);
                target.pop_layer();
            }
            if let Some(slot) = item.asset.as_ref() {
                target.push_clip_layer(Fill::NonZero, transform, &shape);
                if let Some(asset) = slot.ready() {
                    asset.draw(target, content, transform, ink, scale);
                } else if item.label.is_none() {
                    let icon = if slot.completed() { "warning" } else { "image" };
                    let size = (24.0 * scale).min(content.width()).min(content.height());
                    let center = content.center();
                    let icon_rect = Rect::from_center_size(center, (size, size));
                    Asset::Icon(icon).draw(
                        target,
                        icon_rect,
                        transform,
                        placeholder_ink(style),
                        scale,
                    );
                }
                target.pop_layer();
            }
            if let Some(label) = &item.label {
                let focused = self.interaction.focused == Some(node.id);
                let preedit = self.preedit.as_ref().filter(|p| focused && p.id == node.id);
                let (layout, offset) =
                    preedit.map_or((label.visible(), label.offset), |p| (&p.label, p.offset));
                let origin = transform * Affine::translate(offset);
                target.push_clip_layer(Fill::NonZero, transform, &content);
                if let Some((_, anchor, caret)) = self
                    .selection
                    .filter(|s| focused && s.0 == node.id && s.1 != s.2)
                    && preedit.is_none()
                    && !label.placeholder
                {
                    let highlight = style.palette.color("selection").unwrap();
                    draw_selection(
                        target,
                        layout,
                        origin,
                        (label.to_shaped(anchor), label.to_shaped(caret)),
                        highlight,
                    );
                }
                let ink = if preedit.is_none() && label.placeholder {
                    placeholder_ink(style)
                } else {
                    ink
                };
                if preedit.is_none() {
                    label.draw(target, origin, ink);
                } else {
                    draw_label(target, layout, origin, ink);
                }
                let caret = if focused {
                    match preedit {
                        Some(p) if p.cursor.is_some() => p.caret,
                        Some(_) => None,
                        None => label.caret,
                    }
                } else {
                    None
                };
                if let Some(caret) = caret {
                    target.fill(Fill::NonZero, transform, ink, None, &caret, AA);
                }
                target.pop_layer();
            }
        }
    }

    fn paint_diagnostic(&mut self, target: &mut impl PaintScene, scale: f64) {
        let Some(diagnostic) = &mut self.diagnostic else {
            return;
        };
        let pad = 14.0 * scale;
        if self.bounds.width() <= 2.0 * pad || self.bounds.height() <= 2.0 * pad {
            return;
        }
        if diagnostic.viewport != self.viewport {
            let style = TextStyle {
                size: 14.0,
                align: TextAlign::Left,
                wrap: TextWrap::Wrap,
                ..TextStyle::default()
            };
            self.shaper.shape(
                &mut diagnostic.layout,
                &diagnostic.text,
                style,
                scale as f32,
                None,
            );
            diagnostic
                .layout
                .break_all_lines(Some((self.bounds.width() - 2.0 * pad) as f32));
            diagnostic.viewport = self.viewport;
        }
        let height =
            (f64::from(diagnostic.layout.height()) + 2.0 * pad).min(self.bounds.height() * 0.45);
        let panel = Rect::new(
            self.bounds.x0,
            self.bounds.y1 - height,
            self.bounds.x1,
            self.bounds.y1,
        );
        let bg = Color::from_rgb8(42, 25, 27);
        let ink = Color::from_rgb8(255, 228, 222);
        target.fill(Fill::NonZero, Affine::IDENTITY, bg, None, &panel, AA);
        target.fill(
            Fill::NonZero,
            Affine::IDENTITY,
            Color::from_rgb8(228, 116, 111),
            None,
            &Rect::new(panel.x0, panel.y0, panel.x1, panel.y0 + 2.0 * scale),
            AA,
        );
        target.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &panel);
        draw_label(
            target,
            &diagnostic.layout,
            Affine::translate((panel.x0 + pad, panel.y0 + pad)),
            ink,
        );
        target.pop_layer();
    }
}

fn clamp_byte(text: &str, index: usize) -> usize {
    let mut byte = index.min(text.len());
    while !text.is_char_boundary(byte) {
        byte -= 1;
    }
    byte
}

pub(super) fn focusable(node: &Node) -> bool {
    !node.attrs.disabled
        && (node.click.is_some()
            || (node.kind == Kind::Input && node.input.is_some())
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

fn placeholder_ink(style: &Resolved) -> Color {
    if style.high_contrast {
        return contrast_ink(style.surface());
    }
    let muted = style.palette.color("muted").unwrap();
    if contrast(muted, style.surface()) >= 4.5 {
        muted
    } else {
        contrast_ink(style.surface())
    }
}

#[cfg(test)]
mod tests {
    use ui_bytecode::StyleRule;
    use ui_vm::Value;

    use super::*;
    use crate::app::Identity;

    fn node(id: NodeId, kind: Kind, parent: Option<usize>, properties: &[(&str, i64)]) -> Node {
        let mut style = ui_bytecode::Style::default();
        for &(field, value) in properties {
            style
                .property(StyleRule::default(), field, [value, 0, 0, 0])
                .unwrap();
        }
        Node {
            id,
            kind,
            parent,
            identity: Identity::Root,
            style: style.into(),
            text: String::new(),
            placeholder: String::new(),
            click: (kind == Kind::Button).then_some(Value::Int(0)),
            input: None,
            render: None,
            attrs: Default::default(),
        }
    }

    #[test]
    fn press_feedback_only_tints_controls_without_an_active_style() {
        use anyrender::ImageRenderer;
        use anyrender_vello_cpu::VelloCpuImageRenderer;

        let mut renderer = VelloCpuImageRenderer::new(40, 40);
        let mut press = |mut target: Node, authored: bool| {
            let mut style = ui_bytecode::Style::default();
            let base = StyleRule::default();
            style
                .property(base, "background", [0xffffff, 0, 0, 0])
                .unwrap();
            if authored {
                style
                    .property(
                        base.and("active", 0).unwrap(),
                        "background",
                        [0xff0000, 0, 0, 0],
                    )
                    .unwrap();
            }
            if target.attrs.selected {
                style
                    .property(
                        base.and("selected", 0).unwrap(),
                        "background",
                        [0x00ff00, 0, 0, 0],
                    )
                    .unwrap();
            }
            target.style = style.into();
            let mut scene = Scene {
                nodes: vec![target],
                ..Scene::default()
            };
            scene.reindex();
            let mut painter = Painter::default();
            painter.prepare(&scene, (40, 40), 1.);
            let hit = painter.hit_node(20., 20.);
            let active = painter.set_pressed(&scene, hit);
            let mut pixels = Vec::new();
            renderer.reset();
            renderer.render_to_vec(
                |target| painter.paint(&scene, target, (40, 40), 1., hit, None, active),
                &mut pixels,
            );
            let center = 4 * (20 * 40 + 20);
            (
                painter.interaction.active,
                [pixels[center], pixels[center + 1], pixels[center + 2]],
            )
        };
        let idle = (None, [255; 3]);
        for kind in [Kind::Column, Kind::Row, Kind::Text] {
            assert_eq!(press(node(1, kind, None, &[]), false), idle);
        }
        for name in ["wheel", "key_down", "click", "pointer_down"] {
            let mut container = node(1, Kind::Column, None, &[]);
            container.attrs.handlers.push(crate::app::events::Handler {
                name: name.into(),
                capture: false,
                callback: Value::Int(0),
            });
            assert_eq!(press(container, false), idle);
        }
        for role in ["checkbox", "radio", "switch", "link", "slider"] {
            let mut control = node(1, Kind::Button, None, &[]);
            control.attrs.role = role.into();
            assert_eq!(press(control, false), idle, "{role}");
        }
        let mut selected = node(1, Kind::Button, None, &[]);
        selected.attrs.selected = true;
        assert_eq!(press(selected, true), (Some(1), [0, 255, 0]));
        let mut input = node(1, Kind::Input, None, &[]);
        input.click = Some(Value::Int(0)); // Submit isn't a pointer activation.
        assert_eq!(press(input, false), idle);
        let mut disabled = node(1, Kind::Button, None, &[]);
        disabled.attrs.disabled = true;
        assert_eq!(press(disabled, true), idle);
        let (active, rgb) = press(node(1, Kind::Button, None, &[]), false);
        assert_eq!(active, Some(1));
        assert!(rgb.iter().all(|v| (223..=225).contains(v)), "{rgb:?}");
        for kind in [Kind::Button, Kind::Column] {
            assert_eq!(
                press(node(1, kind, None, &[]), true),
                (Some(1), [255, 0, 0])
            );
        }
    }

    #[test]
    fn overlay_thumbs_paint_after_children_and_do_not_intercept_hits() {
        use anyrender::ImageRenderer;
        use anyrender_vello_cpu::VelloCpuImageRenderer;
        let mut scene = Scene {
            nodes: vec![
                node(
                    1,
                    Kind::Column,
                    None,
                    &[("start", 0), ("cross", 1), ("overflow", 2)],
                ),
                node(
                    2,
                    Kind::Button,
                    Some(0),
                    &[("width", 160), ("height", 160), ("background", 0xffffff)],
                ),
            ],
            ..Scene::default()
        };
        scene.reindex();
        let mut painter = Painter::default();
        let mut renderer = VelloCpuImageRenderer::new(80, 80);
        let mut render = |hover| {
            let mut pixels = Vec::new();
            renderer.reset();
            renderer.render_to_vec(
                |target| painter.paint(&scene, target, (80, 80), 1., hover, None, None),
                &mut pixels,
            );
            let sample = |x, y| pixels[4usize * (80usize * y + x)];
            [sample(75usize, 15usize), sample(15, 75), sample(75, 60)]
        };
        let idle = render(None);
        let hover = render(Some(2));
        assert!(hover[0] < idle[0] && idle[0] < 255);
        assert!(hover[1] < idle[1] && idle[1] < 255);
        assert_eq!(hover[2], 255);
        assert_eq!(painter.hit(75., 15.), Some(2));
        let hit = painter.hit_scrollbar(&scene, 70., 15.).unwrap();
        assert!(hit.vertical && hit.on_thumb);
        let track = painter.hit_scrollbar(&scene, 60., 75.).unwrap();
        assert!(!track.vertical && !track.on_thumb);
        painter.drag_scrollbar(track, 60., 75.);
        assert_eq!(painter.nodes[&1].scroll, Vec2::new(80., 0.));
        assert!(painter.hit_scrollbar(&scene, 81., 15.).is_none());
    }

    #[test]
    fn scrollbar_respects_sibling_occlusion_and_modal_scope() {
        let mut scene = Scene {
            nodes: vec![
                node(1, Kind::Column, None, &[("layout", 65)]),
                node(
                    2,
                    Kind::Column,
                    Some(0),
                    &[("overflow", 2), ("start", 0), ("height", 80), ("width", 80)],
                ),
                node(3, Kind::Button, Some(1), &[("width", 80), ("height", 200)]),
                node(
                    4,
                    Kind::Button,
                    Some(0),
                    &[
                        ("position", 1),
                        ("top", 0),
                        ("right", 0),
                        ("width", 40),
                        ("height", 30),
                    ],
                ),
            ],
            ..Scene::default()
        };
        scene.reindex();
        let mut painter = Painter::default();
        painter.prepare(&scene, (80, 80), 1.);
        assert_eq!(painter.nodes[&2].scroll_max.y, 120.);
        assert_eq!(painter.hit_node(75., 60.), Some(3));
        assert_eq!(painter.hit_node(75., 15.), Some(4));
        assert!(painter.hit_scrollbar(&scene, 75., 15.).is_none());
        assert_eq!(painter.hit_scrollbar(&scene, 75., 60.).unwrap().node, 2);
        scene.modal = Some(3);
        assert!(painter.hit_scrollbar(&scene, 75., 60.).is_none());
    }

    #[test]
    fn shadows_and_rings_cull_by_ink_not_pointer_geometry() {
        let mut raw = ui_bytecode::Style::default();
        let base = StyleRule::default();
        for (name, n) in [
            ("width", 20),
            ("height", 20),
            ("position", 1),
            ("left", 120),
            ("top", 10),
        ] {
            raw.property(base, name, [n, 0, 0, 0]).unwrap();
        }
        raw.shadow_layer(
            base,
            ui_bytecode::Utility::InsetShadow,
            [-100, 0, 50, 10],
            255,
        )
        .unwrap();
        raw.shadow_layer(base, ui_bytecode::Utility::Outset, [-2, 0, 3, -2], 255)
            .unwrap();
        let focus = base.and("focus", 0).unwrap();
        raw.property(focus, "ring", [3, 18, 255, 0]).unwrap();
        raw.shadow_layer(
            base.and("active", 0).unwrap(),
            ui_bytecode::Utility::Outset,
            [-19, 0, 3, 2],
            255,
        )
        .unwrap();
        let mut child = node(2, Kind::Button, Some(0), &[]);
        child.style = raw.into();
        let mut scene = Scene {
            nodes: vec![node(1, Kind::Column, None, &[("overflow", 1)]), child],
            ..Scene::default()
        };
        scene.reindex();
        let mut painter = Painter::default();
        painter.prepare(&scene, (100, 60), 1.);
        assert_eq!(
            painter.nodes[&2].paint_bounds,
            Rect::new(-10., -8., 26., 28.)
        );
        assert!(!painter.visible.contains(&2));
        painter.set_focus(Some(2));
        painter.prepare(&scene, (100, 60), 1.);
        assert!(painter.visible.contains(&2));
        assert_eq!(painter.nodes[&2].paint_bounds.x0, -22.);
        assert_eq!(painter.hit(99., 20.), None);
        painter.set_focus(None);
        painter.set_pressed(&scene, Some(2));
        painter.prepare(&scene, (100, 60), 1.);
        assert_eq!(painter.nodes[&2].paint_bounds.x0, -27.);
        assert!(painter.visible.contains(&2));
    }

    #[test]
    fn main_axis_start_does_not_collapse_stretched_cards_or_clip_natural_text() {
        let mut label = node(5, Kind::Text, Some(0), &[("text_size", 15)]);
        label.text = "4 行 · 43 个字符".into();
        let mut scene = Scene {
            nodes: vec![
                node(1, Kind::Column, None, &[("cross", 4), ("start", 0)]),
                node(
                    2,
                    Kind::Column,
                    Some(0),
                    &[("layout", 2), ("cross", 4), ("start", 0)],
                ),
                node(3, Kind::Column, Some(1), &[]),
                node(4, Kind::Column, Some(1), &[]),
                label,
            ],
            ..Scene::default()
        };
        scene.reindex();
        let mut painter = Painter::default();
        painter.prepare(&scene, (800, 400), 1.0);
        assert_eq!(painter.rect(3).unwrap().width(), 400.0);
        assert_eq!(painter.rect(4).unwrap().x1, 800.0);
        scene.nodes[0].style = ui_bytecode::Style::default().into();
        painter.invalidate(1);
        painter.prepare(&scene, (800, 400), 1.0);
        let text = painter.nodes[&5].label.as_ref().unwrap().visible();
        assert_eq!(text.len(), 1);
        assert!(f64::from(text.height().floor()) <= painter.rect(5).unwrap().height());
    }

    #[test]
    fn nested_scroll_moves_only_its_pane_and_clamps_after_unmount() {
        let button = |id, parent| {
            node(
                id,
                Kind::Button,
                Some(parent),
                &[("width", 40), ("height", 24)],
            )
        };
        let mut scene = Scene {
            nodes: vec![
                node(1, Kind::Row, None, &[("start", 0), ("overflow", 1)]),
                node(
                    2,
                    Kind::Column,
                    Some(0),
                    &[("start", 0), ("width", 40), ("height", 48), ("overflow", 2)],
                ),
                button(3, 1),
                button(4, 1),
                button(5, 1),
                node(
                    6,
                    Kind::Column,
                    Some(0),
                    &[("start", 0), ("width", 40), ("height", 48), ("overflow", 2)],
                ),
                button(7, 5),
                button(8, 5),
                button(9, 5),
            ],
            ..Scene::default()
        };
        scene.reindex();
        let mut painter = Painter::default();
        painter.prepare(&scene, (80, 48), 1.0);
        assert_eq!(painter.hit(20.0, 12.0), Some(3));
        assert_eq!(painter.hit(60.0, 12.0), Some(7));
        assert_eq!(painter.scrollbar_owner(Some(3)), Some(2));
        assert_eq!(painter.scrollbar_owner(Some(7)), Some(6));
        assert_eq!(painter.scrollbar_owner(Some(1)), None);
        assert!(painter.scroll_at(20.0, 36.0, 100.0));
        assert_eq!(painter.hit(20.0, 36.0), Some(5));
        assert_eq!(painter.hit(60.0, 12.0), Some(7));
        assert_eq!(painter.visible_rect(3), None);

        scene.nodes.remove(4);
        for node in &mut scene.nodes[5..] {
            node.parent = Some(4);
        }
        scene.reindex();
        painter.structure_changed();
        painter.prepare(&scene, (80, 48), 1.0);
        assert_eq!(painter.hit(20.0, 12.0), Some(3));
        assert!(!painter.scroll_at(20.0, 36.0, 100.0));
    }

    #[test]
    fn clipped_rows_can_be_revealed_and_hit_after_scrolling_both_ways() {
        let mut scene = Scene::default();
        scene.nodes.push(node(
            1,
            Kind::Column,
            None,
            &[("start", 0), ("cross", 1), ("overflow", 2)],
        ));
        for i in 0..1000 {
            let parent = scene.nodes.len();
            scene.nodes.push(node(
                2 + i * 2,
                Kind::Row,
                Some(0),
                &[("height", 24), ("start", 0)],
            ));
            scene.nodes.push(node(
                3 + i * 2,
                Kind::Button,
                Some(parent),
                &[("width", 64), ("height", 24)],
            ));
        }
        scene.reindex();
        let mut painter = Painter::default();
        painter.prepare(&scene, (100, 96), 1.0);
        assert_eq!(painter.visible_rect(2001), None);
        assert_eq!(painter.hit(10.0, 12.0), Some(3));
        for (target, y) in [(2001, 84.0), (3, 12.0)] {
            painter.reveal(target);
            assert_eq!(painter.hit(10.0, y), Some(target));
            assert_eq!(painter.hit_node(10.0, y), Some(target));
            assert_eq!(painter.local_position(target, 10.0, y), Some((10.0, 12.0)));
            assert!(painter.visible.len() <= 9);
        }
        assert!(painter.scroll_at(10.0, 12.0, 25.0));
        assert_eq!(painter.visible_rect(3), None);
        assert_eq!(painter.local_position(3, 10.0, 12.0), Some((10.0, 37.0)));
    }

    #[test]
    fn moving_a_button_into_a_modal_updates_inherited_text_and_hits() {
        let mut root = node(1, Kind::Row, None, &[("start", 0)]);
        root.attrs.contrast = "normal".into();
        let mut button = node(3, Kind::Button, Some(1), &[]);
        button.text = "Open".into();
        let mut modal = node(
            4,
            Kind::Column,
            Some(0),
            &[("width", 112), ("text_size", 32), ("text_color", 0x2478aa)],
        );
        modal.attrs.modal = true;
        let mut scene = Scene {
            nodes: vec![
                root,
                node(2, Kind::Column, Some(0), &[("width", 112)]),
                button,
                modal,
            ],
            ..Scene::default()
        };
        scene.reindex();
        let mut painter = Painter::default();
        painter.prepare(&scene, (256, 108), 1.0);

        let before = painter.rect(3).unwrap().height();
        let (x, y) = painter.center(3);
        assert_eq!(painter.hit(x, y), None);

        scene.nodes.swap(2, 3);
        scene.nodes[3].parent = Some(2);
        scene.reindex();
        painter.structure_changed();
        painter.prepare(&scene, (256, 108), 1.0);

        assert!(painter.rect(3).unwrap().height() > before);
        assert_eq!(
            painter.nodes[&3].style.ink,
            Some(Color::from_rgb8(0x24, 0x78, 0xaa))
        );
        let (x, y) = painter.center(3);
        assert_eq!(painter.hit(x, y), Some(3));

        scene.nodes[2].attrs.disabled = true;
        painter.invalidate(4);
        painter.prepare(&scene, (256, 108), 1.0);
        assert_eq!(painter.hit(x, y), None);
    }

    #[test]
    fn responsive_grid_uses_logical_width_and_transformed_hit_geometry() {
        let child = |id| node(id, Kind::Button, Some(0), &[("width", 32), ("height", 20)]);
        let mut root = node(1, Kind::Column, None, &[]);
        let mut style = ui_bytecode::Style::default();
        style
            .property(StyleRule::default(), "layout", [1, 0, 0, 0])
            .unwrap();
        let wide = StyleRule::default().and("min_width", 80).unwrap();
        style.property(wide, "layout", [2, 0, 0, 0]).unwrap();
        root.style = style.into();
        let mut scene = Scene {
            nodes: vec![root, child(2), child(3)],
            ..Scene::default()
        };
        scene.reindex();
        let mut painter = Painter::default();
        painter.prepare(&scene, (100, 100), 2.0);
        assert!(painter.rect(2).unwrap().y0 < painter.rect(3).unwrap().y0);
        painter.prepare(&scene, (200, 100), 2.0);
        let (first, second) = (painter.rect(2).unwrap(), painter.rect(3).unwrap());
        assert_eq!(first.y0, second.y0);
        assert!(first.x1 <= second.x0);
        let mut translated = ui_bytecode::Style::default();
        translated
            .property(StyleRule::default(), "width", [32, 0, 0, 0])
            .unwrap();
        translated
            .property(StyleRule::default(), "height", [20, 0, 0, 0])
            .unwrap();
        translated
            .property(StyleRule::default(), "translate", [-8, 0, 0, 0])
            .unwrap();
        scene.nodes[2].style = translated.into();
        painter.invalidate(3);
        painter.prepare(&scene, (200, 100), 2.0);
        let (x, y) = painter.center(3);
        assert_eq!(painter.hit(x, y), Some(3));
        assert_eq!(painter.rect(3).unwrap().x0, second.x0 - 16.0);
    }

    #[test]
    fn local_transform_can_bring_an_overflowing_child_back_into_view() {
        let button = |dx| {
            node(
                3,
                Kind::Button,
                Some(2),
                &[("width", 36), ("height", 24), ("translate", dx)],
            )
        };
        let mut scene = Scene {
            nodes: vec![
                node(1, Kind::Row, None, &[("start", 0), ("overflow", 1)]),
                node(4, Kind::Row, Some(0), &[("width", 140)]),
                node(2, Kind::Row, Some(0), &[("width", 36), ("height", 24)]),
                button(0),
            ],
            ..Scene::default()
        };
        scene.reindex();
        let mut painter = Painter::default();
        painter.prepare(&scene, (100, 24), 1.0);
        assert_eq!(painter.visible_rect(3), None);
        for (offset, expected) in [(-120, Some(3)), (0, None)] {
            scene.nodes[3] = button(offset);
            painter.mark_changed(3, false);
            painter.prepare(&scene, (100, 24), 1.0);
            assert_eq!(painter.hit(30.0, 12.0), expected);
        }
    }

    #[test]
    fn hover_visual_change_respects_the_prepared_logical_viewport() {
        let mut responsive = node(3, Kind::Button, Some(0), &[]);
        let mut style = ui_bytecode::Style::default();
        for (field, value) in [("width", 20), ("height", 20)] {
            style
                .property(StyleRule::default(), field, [value, 0, 0, 0])
                .unwrap();
        }
        let hover_wide = StyleRule::default()
            .and("hover", 0)
            .unwrap()
            .and("min_width", 80)
            .unwrap();
        style
            .property(hover_wide, "translate", [12, 0, 0, 0])
            .unwrap();
        responsive.style = style.into();
        let mut scene = Scene {
            nodes: vec![
                node(1, Kind::Row, None, &[]),
                node(2, Kind::Button, Some(0), &[("width", 20), ("height", 20)]),
                responsive,
            ],
            ..Scene::default()
        };
        scene.reindex();

        let mut painter = Painter::default();
        assert!(painter.hover_affects_paint(2));
        painter.prepare(&scene, (120, 80), 2.0);
        assert!(!painter.hover_affects_paint(2));
        assert!(!painter.hover_affects_paint(3));
        assert!(painter.hover_affects_paint(99));

        let before = painter.bounds_for(3);
        painter.set_hover(Some(3));
        painter.prepare(&scene, (120, 80), 2.0);
        assert_eq!(painter.bounds_for(3), before);

        painter.prepare(&scene, (200, 80), 2.0);
        assert!(painter.hover_affects_paint(3));
        let moved = painter.rect(3).unwrap();
        painter.set_hover(None);
        painter.prepare(&scene, (200, 80), 2.0);
        let resting = painter.rect(3).unwrap();
        assert_eq!(moved.x0 - resting.x0, 24.0);
        let edge = Point::new(resting.x0 + 1.0, resting.center().y);
        assert_eq!(painter.hit(edge.x, edge.y), Some(3));
        painter.set_hover(Some(3));
        painter.prepare(&scene, (200, 80), 2.0);
        assert_ne!(painter.hit(edge.x, edge.y), Some(3));

        painter.invalidate(2);
        assert!(painter.hover_affects_paint(2));
        painter.prepare(&scene, (200, 80), 2.0);
        assert!(!painter.hover_affects_paint(2));
    }

    #[test]
    fn hover_ink_reaches_nested_text_and_focus_visible_changes_its_layout() {
        let mut card = node(2, Kind::Column, Some(0), &[]);
        card.click = Some(Value::Int(0));
        let mut card_style = ui_bytecode::Style::default();
        let hover = StyleRule::default().and("hover", 0).unwrap();
        card_style
            .property(hover, "text_color", [0xc03142, 0, 0, 0])
            .unwrap();
        card.style = card_style.into();
        let mut caption = node(4, Kind::Button, Some(2), &[]);
        let mut caption_style = ui_bytecode::Style::default();
        let focus_visible = StyleRule::default().and("focus_visible", 0).unwrap();
        caption_style
            .property(focus_visible, "text_size", [32, 0, 0, 0])
            .unwrap();
        caption.style = caption_style.into();
        caption.text = "Open details".into();
        let mut root = node(1, Kind::Column, None, &[("start", 0), ("cross", 4)]);
        root.attrs.contrast = "normal".into();
        let mut scene = Scene {
            nodes: vec![root, card, node(3, Kind::Column, Some(1), &[]), caption],
            ..Scene::default()
        };
        scene.reindex();

        let mut painter = Painter::default();
        painter.prepare(&scene, (260, 180), 1.0);
        let resting = painter.rect(4).unwrap();
        let original_ink = painter.nodes[&4].style.ink;
        assert!(painter.hover_affects_paint(2));

        painter.set_hover(Some(2));
        painter.prepare(&scene, (260, 180), 1.0);
        assert_eq!(painter.rect(4), Some(resting));
        assert_eq!(
            painter.nodes[&4].style.ink,
            Some(Color::from_rgb8(0xc0, 0x31, 0x42))
        );

        painter.set_focus(Some(4));
        painter.prepare(&scene, (260, 180), 1.0);
        assert!(painter.rect(4).unwrap().height() > resting.height());

        // Apply both changes before preparation, with one candidate below the other.
        painter.set_hover(None);
        painter.set_focus_visible(false);
        painter.prepare(&scene, (260, 180), 1.0);
        assert_eq!(painter.rect(4), Some(resting));
        assert_eq!(painter.nodes[&4].style.ink, original_ink);
    }

    #[test]
    fn interaction_layout_updates_stacked_child_hits() {
        let mut root = node(1, Kind::Column, None, &[]);
        let mut style = ui_bytecode::Style::default();
        let hover = StyleRule::default().and("hover", 0).unwrap();
        style
            .property(StyleRule::default(), "start", [0; 4])
            .unwrap();
        style.property(hover, "layout", [65, 0, 0, 0]).unwrap();
        root.style = style.into();
        root.click = Some(Value::Int(0));
        let mut scene = Scene {
            nodes: vec![
                root,
                node(2, Kind::Button, Some(0), &[("width", 36), ("height", 24)]),
                node(3, Kind::Button, Some(0), &[("width", 36), ("height", 24)]),
            ],
            ..Scene::default()
        };
        scene.reindex();

        let mut painter = Painter::default();
        painter.prepare(&scene, (72, 60), 1.0);
        let (x, y) = painter.center(2);
        assert_eq!(painter.hit(x, y), Some(2));
        painter.set_hover(Some(1));
        painter.prepare(&scene, (72, 60), 1.0);
        assert_eq!(painter.rect(2), painter.rect(3));
        let (x, y) = painter.center(2);
        assert_eq!(painter.hit(x, y), Some(3));
        painter.set_hover(None);
        painter.prepare(&scene, (72, 60), 1.0);
        let (x, y) = painter.center(2);
        assert_eq!(painter.hit(x, y), Some(2));
    }

    #[test]
    fn password_geometry_reports_original_bytes_and_masks_composition() {
        let mut input = node(2, Kind::Input, Some(0), &[("width", 116), ("height", 36)]);
        input.attrs.mode = "password".into();
        input.text = "中a👩‍💻".into();
        let len = input.text.len();
        let mut scene = Scene {
            nodes: vec![node(1, Kind::Column, None, &[]), input],
            ..Scene::default()
        };
        scene.reindex();
        let mut painter = Painter::default();
        painter.set_focus(Some(2));
        painter.set_selection(2, 3, 4);
        assert_eq!(painter.caret_rect(2), None);
        painter.prepare(&scene, (160, 80), 1.0);
        let (x, y) = painter.center(2);
        assert_eq!(painter.text_position(2, x - 300.0, y), Some(0));
        assert_eq!(painter.text_position(2, x + 300.0, y), Some(len));
        painter.set_preedit(2, "事".into(), Some(3));
        painter.prepare(&scene, (160, 80), 1.0);
        assert_eq!(painter.preedit.as_ref().unwrap().combined, "•••");
        assert!(painter.caret_rect(2).is_some());
    }
}
