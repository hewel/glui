use std::ops::Range;

use kurbo::{Affine, Point, Rect, Vec2};
use taffy::{
    compute::compute_leaf_layout,
    geometry::Point as FlexPoint,
    prelude::{
        AlignItems, AvailableSpace, Display, FlexDirection, FlexWrap, FromLength, FromPercent,
        JustifyContent, Line, Position, Rect as FlexRect, Size, Style as FlexStyle, TaffyAuto,
        TraversePartialTree, auto, evenly_sized_tracks, length, line, percent, span,
    },
    style::{Direction, Overflow as FlexOverflow},
};
use ui_bytecode::{Kind, StyleRule};

use super::{
    Interaction, Node, NodeId, PaintedNode, Painter, Scene, ValueForText, contrast, contrast_ink,
    focusable,
};
use crate::app::{
    access,
    style::{Dimension, Overflow, Resolved, TextAlign, TextWrap},
};

pub(super) fn content_rect(item: &PaintedNode, scale: f64) -> Rect {
    content_rect_parts(item.rect, &item.style, scale)
}

pub(super) fn content_rect_parts(rect: Rect, style: &Resolved, scale: f64) -> Rect {
    let p = style.padding;
    let [top, right, bottom, left] = style.border_px(scale as f32).map(f64::from);
    let x = rect.x0 + f64::from(p.left) * scale + left;
    let y = rect.y0 + f64::from(p.top) * scale + top;
    Rect::new(
        x,
        y,
        (rect.x1 - f64::from(p.right) * scale - right).max(x),
        (rect.y1 - f64::from(p.bottom) * scale - bottom).max(y),
    )
}

pub(super) fn wraps(node: &Node, style: &Resolved) -> bool {
    if node.kind == super::Kind::Input && node.attrs.mode != "multiline" {
        return false;
    }
    !matches!(style.text.wrap, TextWrap::NoWrap | TextWrap::Truncate)
}

impl Interaction {
    fn candidates(self, previous: Self) -> [Option<NodeId>; 6] {
        let hover_changed = self.hovered != previous.hovered;
        let focus_changed =
            self.focused != previous.focused || self.focus_visible != previous.focus_visible;
        let active_changed = self.active != previous.active;
        [
            previous.hovered.filter(|_| hover_changed),
            self.hovered.filter(|_| hover_changed),
            previous.focused.filter(|_| focus_changed),
            self.focused.filter(|_| focus_changed),
            previous.active.filter(|_| active_changed),
            self.active.filter(|_| active_changed),
        ]
    }

    fn states(self, id: NodeId) -> u8 {
        let focused = self.focused == Some(id);
        flag(self.hovered == Some(id), StyleRule::HOVER)
            | flag(focused, StyleRule::FOCUS)
            | flag(focused && self.focus_visible, StyleRule::FOCUS_VISIBLE)
            | flag(self.active == Some(id), StyleRule::ACTIVE)
    }
}

struct LayoutPass {
    root: NodeId,
    viewport: Size<f32>,
    zoom: f32,
    logical_width: f64,
    scroll_scale: Option<f64>,
    modal: Option<Range<usize>>,
    viewport_changed: bool,
    refresh_sources: bool,
    resolve_all: bool,
    layout_changed: bool,
    geometry_changed: bool,
}

impl Painter {
    fn sync_tree(&mut self, scene: &Scene) -> bool {
        for (index, node) in scene.nodes.iter().enumerate() {
            let item = self.nodes.entry(node.id).or_insert_with(|| {
                PaintedNode::new(
                    self.tree
                        .new_leaf_with_context(FlexStyle::default(), node.id)
                        .unwrap(),
                )
            });
            item.seen = true;
            item.children.clear();
            let id = item.taffy;
            let parent = node.parent.map(|index| scene.nodes[index].id);
            let depth = parent.map_or(0, |parent| {
                let item = self.nodes.get_mut(&parent).unwrap();
                item.children.push(id);
                item.depth + 1
            });
            let item = self.nodes.get_mut(&node.id).unwrap();
            item.parent_changed = item.parent != parent;
            item.parent = parent;
            item.depth = depth;
            item.index = index;
            item.subtree_end = index + 1;
        }
        for node in scene.nodes.iter().rev() {
            let item = &self.nodes[&node.id];
            if let Some(parent) = item.parent {
                let end = item.subtree_end;
                let item = self.nodes.get_mut(&parent).unwrap();
                item.subtree_end = item.subtree_end.max(end);
            }
        }
        let mut changed = self.order.first().copied() != scene.nodes.first().map(|node| node.id);
        // Detach changed sibling lists in bulk before removing or reparenting
        // nodes. Taffy's per-child removal rescans siblings and shifts the
        // list, and attaching before detaching can create transient cycles.
        for &id in &self.order {
            let item = &self.nodes[&id];
            let id = item.taffy;
            let old_len = self.tree.child_count(id);
            if old_len != 0
                && (!item.seen
                    || old_len != item.children.len()
                    || item.children.iter().enumerate().any(|(index, &child)| {
                        self.tree.child_at_index(id, index).unwrap() != child
                    }))
            {
                self.tree.set_children(id, &[]).unwrap();
                changed = true;
            }
        }
        self.nodes.retain(|_, item| {
            if std::mem::take(&mut item.seen) {
                true
            } else {
                self.tree.remove(item.taffy).unwrap();
                false
            }
        });
        self.order.clear();
        for node in &scene.nodes {
            self.order.push(node.id);
            let item = &self.nodes[&node.id];
            if !item.children.is_empty() && self.tree.child_count(item.taffy) == 0 {
                self.tree.set_children(item.taffy, &item.children).unwrap();
                changed = true;
            }
        }
        changed
    }

    pub(super) fn layout(&mut self, scene: &Scene, size: (u32, u32), scale: f64) {
        let structure_changed =
            std::mem::take(&mut self.structure_dirty) || self.viewport.is_none();
        let viewport_changed = self.viewport != Some((size, scale));
        let logical_width = f64::from(size.0) / scale;
        let resolve_all = self
            .viewport
            .is_none_or(|(size, scale)| f64::from(size.0) / scale != logical_width)
            || self.system_dark != self.resolved_dark;
        let refresh_all = std::mem::take(&mut self.refresh_all)
            || structure_changed
            || viewport_changed
            || resolve_all;
        let previous = std::mem::replace(&mut self.styled_interaction, self.interaction);
        self.resolved_dark = self.system_dark;
        let tree_changed = structure_changed && self.sync_tree(scene);
        let zoom = scale as f32;
        let viewport = Size {
            width: size.0 as f32,
            height: size.1 as f32,
        };
        let old_zoom = self.viewport.map_or(scale, |(_, old)| old);
        self.viewport = Some((size, scale));
        self.bounds = Rect::new(0.0, 0.0, f64::from(size.0), f64::from(size.1));
        if refresh_all {
            // Queued preorder indices describe the old tree.
            self.invalidated.clear();
        }
        let Some(&root) = self.order.first() else {
            self.visible.clear();
            return;
        };
        let mut pass = LayoutPass {
            root,
            viewport,
            zoom,
            logical_width,
            scroll_scale: (old_zoom != scale).then(|| scale / old_zoom),
            modal: scene
                .modal
                .map(|start| start..self.nodes[&scene.nodes[start].id].subtree_end),
            viewport_changed,
            refresh_sources: refresh_all || !self.invalidated.is_empty(),
            resolve_all,
            layout_changed: tree_changed || viewport_changed,
            geometry_changed: false,
        };
        if refresh_all {
            for node in &scene.nodes {
                let inherited = node
                    .parent
                    .is_some_and(|p| self.nodes[&scene.nodes[p].id].inherited_changed);
                self.refresh_node(node, &mut pass, inherited);
            }
        } else {
            self.apply_changes(scene, &mut pass, previous);
        }
        if pass.refresh_sources {
            self.assets.trim();
        }
        if !pass.layout_changed {
            if pass.geometry_changed {
                self.update_visible();
            }
            self.assets.start_pending();
            return;
        }
        self.editor_dirty = true;
        let nodes = &mut self.nodes;
        self.tree
            .compute_layout_with_measure(
                nodes[&root].taffy,
                viewport.map(AvailableSpace::Definite),
                |input, _, context, style| {
                    compute_leaf_layout(
                        input,
                        style,
                        |_, _| 0.0,
                        |known, available| {
                            let Some(item) = context.and_then(|id| nodes.get_mut(id)) else {
                                return Size::ZERO;
                            };
                            if let Some(label) = &mut item.label {
                                return label.measure(
                                    known.width,
                                    available.width,
                                    item.wrap,
                                    zoom,
                                    item.kind == Some(super::Kind::Input),
                                );
                            }
                            let mut size = item
                                .asset
                                .as_ref()
                                .and_then(|slot| slot.ready())
                                .map_or(Size::ZERO, |asset| asset.size(zoom, item.style.text.size));
                            if size.width > 0.0 && size.height > 0.0 {
                                let aspect = size.width / size.height;
                                size.width = known
                                    .width
                                    .or_else(|| known.height.map(|h| h * aspect))
                                    .unwrap_or(size.width);
                                size.height = known
                                    .height
                                    .or_else(|| known.width.map(|w| w / aspect))
                                    .unwrap_or(size.height);
                            }
                            size
                        },
                    )
                },
            )
            .unwrap();

        for node in &scene.nodes {
            let item = self.nodes.get_mut(&node.id).unwrap();
            let layout = self.tree.layout(item.taffy).unwrap();
            item.location = Vec2::new(f64::from(layout.location.x), f64::from(layout.location.y));
            let rect = Rect::new(
                0.0,
                0.0,
                f64::from(layout.size.width),
                f64::from(layout.size.height),
            );
            if item.rect != rect {
                item.rect = rect;
                *item.fragment.get_mut() = None;
            }
            item.clips = node.id == root || item.style.overflow != Overflow::Visible;
            item.popup =
                item.style.absolute && matches!(node.attrs.role.as_str(), "listbox" | "tooltip");
            item.scroll_enabled = item.style.overflow == Overflow::Scroll
                || (node.id == root && item.style.overflow != Overflow::Clip);
            let overflow = if item.scroll_enabled {
                let reversed = layout.scrollable_overflow_rect.is_reversed();
                Vec2::new(
                    f64::from(layout.scroll_width().max(0.0)) * if reversed.x { -1.0 } else { 1.0 },
                    f64::from(layout.scroll_height().max(0.0))
                        * if reversed.y { -1.0 } else { 1.0 },
                )
            } else {
                Vec2::ZERO
            };
            item.scroll_min = Vec2::new(overflow.x.min(0.0), overflow.y.min(0.0));
            item.scroll_max = Vec2::new(overflow.x.max(0.0), overflow.y.max(0.0));
            item.clamp_scroll();
            item.fit_label(node, &mut self.shaper, scale);
        }
        self.update_geometry();
    }

    fn apply_changes(&mut self, scene: &Scene, pass: &mut LayoutPass, previous: Interaction) {
        let mut indices = std::mem::take(&mut self.invalidated);
        indices.extend(
            self.interaction
                .candidates(previous)
                .into_iter()
                .flatten()
                .filter_map(|id| self.nodes.get(&id).map(|item| item.index)),
        );
        indices.sort_unstable();
        indices.dedup();
        for index in indices.drain(..) {
            let node = &scene.nodes[index];
            if !self.refresh_node(node, pass, false) {
                continue;
            }
            // Preorder ensures any parent state change is applied before a
            // child candidate. Skip branches that override the inherited change.
            let mut at = index + 1;
            let end = self.nodes[&node.id].subtree_end;
            while at < end {
                let child = &scene.nodes[at];
                if self.refresh_node(child, pass, true) {
                    at += 1;
                } else {
                    at = self.nodes[&child.id].subtree_end;
                }
            }
        }
        self.invalidated = indices;
    }

    fn refresh_node(&mut self, node: &Node, pass: &mut LayoutPass, inherited: bool) -> bool {
        let old = &self.nodes[&node.id];
        let parent = old.parent.map(|id| &self.nodes[&id]);
        let parent_style = parent.map(|item| &item.style);
        let stacking = parent_style.is_some_and(|style| style.stack);
        let (disabled, blocked) = if pass.refresh_sources {
            let disabled = node.attrs.disabled || parent.is_some_and(|item| item.disabled);
            let blocked = disabled
                || pass
                    .modal
                    .as_ref()
                    .is_some_and(|range| !range.contains(&old.index));
            (disabled, blocked)
        } else {
            (old.disabled, old.blocked)
        };
        let state_mask = if pass.resolve_all || old.dirty {
            node.style.state_mask(pass.logical_width)
        } else {
            old.state_mask
        };
        let states = if state_mask == 0 {
            0
        } else {
            (if blocked {
                0
            } else {
                self.interaction.states(node.id)
            } | flag(disabled, StyleRule::DISABLED)
                | flag(node.attrs.selected, StyleRule::SELECTED)
                | flag(node.attrs.checked, StyleRule::CHECKED)
                | flag(node.attrs.invalid, StyleRule::INVALID))
                & state_mask
        };
        let resolve = pass.resolve_all
            || old.dirty
            || old.kind != Some(node.kind)
            || old.states != states
            || old.parent_changed
            || inherited;
        let asset_completed = old.asset.as_ref().is_some_and(|slot| slot.completed());
        let root_resized = node.id == pass.root && pass.viewport_changed;
        if !resolve
            && pass.scroll_scale.is_none()
            && !root_resized
            && old.stacking == stacking
            && old.disabled == disabled
            && old.blocked == blocked
            && old.asset_completed == asset_completed
        {
            if old.inherited_changed {
                self.nodes.get_mut(&node.id).unwrap().inherited_changed = false;
            }
            return false;
        }
        let resolved = resolve.then(|| {
            let mut style =
                node.style
                    .resolve(parent_style, states, pass.logical_width, self.system_dark);
            tune_style(&mut style, node, parent_style.is_none(), &mut self.shaper);
            style
        });
        let item = self.nodes.get_mut(&node.id).unwrap();
        let parent_changed = std::mem::take(&mut item.parent_changed);
        let style = resolved.as_ref().unwrap_or(&item.style);
        let style_changed = resolved.as_ref().is_some_and(|style| *style != item.style);
        // Stacking also changes the placement of direct children, even when
        // the inherited text and palette are unchanged.
        item.inherited_changed = disabled != item.disabled
            || (style_changed
                && (!item.style.inherits_like(style) || item.style.stack != style.stack));
        item.states = states;
        item.state_mask = state_mask;
        let needs_flex = parent_changed
            || pass.scroll_scale.is_some()
            || root_resized
            || item.kind != Some(node.kind)
            || item.stacking != stacking
            || (style_changed && !flex_like(&item.style, style));
        if item.blocked != blocked || style_changed || pass.scroll_scale.is_some() || item.dirty {
            *item.fragment.get_mut() = None;
        }
        let geometry_changed = item.style.shadows != style.shadows
            || item.style.ring != style.ring
            || item.style.translate != style.translate
            || item.style.rotate != style.rotate
            || item.style.scale != style.scale;
        item.disabled = disabled;
        item.blocked = blocked;
        item.interactive = focusable(node) && !blocked;
        item.stacking = stacking;
        let mut asset_changed = false;
        if pass.refresh_sources {
            if item.asset.as_ref().map_or("", |slot| slot.source.as_ref()) != node.attrs.image {
                item.asset =
                    (!node.attrs.image.is_empty()).then(|| self.assets.request(&node.attrs.image));
                item.asset_completed = false;
                asset_changed = true;
            }
            let completed = item.asset.as_ref().is_some_and(|slot| slot.completed());
            if item.asset_completed != completed {
                item.asset_completed = completed;
                asset_changed = true;
            }
        }
        item.dirty = false;
        let needs_rebuild = std::mem::take(&mut item.content_dirty)
            || asset_changed
            || pass.scroll_scale.is_some()
            || item.style.text != style.text
            || item.kind != Some(node.kind);
        if needs_rebuild {
            let wrap = wraps(node, style);
            // Without wrapping the measured size is independent of the parent
            // constraints. Equal metrics leave all of Taffy's cached answers valid.
            let old_size = if !pass.layout_changed
                && !wrap
                && !item.wrap
                && !asset_changed
                && item.kind == Some(node.kind)
            {
                item.label.as_mut().map(|label| {
                    label.measure(
                        None,
                        AvailableSpace::MaxContent,
                        false,
                        pass.zoom,
                        node.kind == Kind::Input,
                    )
                })
            } else {
                None
            };
            item.wrap = wrap;
            item.multiline = node.attrs.mode == "multiline";
            *item.fragment.get_mut() = None;
            item.kind = Some(node.kind);
            let measured = item.label.is_some() || item.asset.is_some() || asset_changed;
            let is_asset = item
                .asset
                .as_ref()
                .is_some_and(|slot| slot.ready().is_some());
            if let Some(value) = ValueForText::new(node, is_asset) {
                item.label.get_or_insert_with(Box::default).rebuild(
                    &mut self.shaper,
                    value,
                    style.text,
                    pass.zoom,
                    node.kind != Kind::Input && !node.attrs.a11y_private,
                );
            } else {
                item.label = None;
            }
            if let (Some(old), Some(label)) = (old_size, &mut item.label)
                && old
                    == label.measure(
                        None,
                        AvailableSpace::MaxContent,
                        false,
                        pass.zoom,
                        node.kind == Kind::Input,
                    )
            {
                self.editor_dirty = true;
            } else if measured || item.label.is_some() {
                self.tree.mark_dirty(item.taffy).unwrap();
                pass.layout_changed = true;
            }
        }
        if let Some(style) = resolved {
            item.style = style;
        }
        if needs_flex {
            let flex = flex_style(
                node,
                &item.style,
                pass.zoom,
                (node.id == pass.root).then_some(pass.viewport),
                stacking,
            );
            if self.tree.style(item.taffy).unwrap() != &flex {
                self.tree.set_style(item.taffy, flex).unwrap();
                pass.layout_changed = true;
            }
        }
        if let Some(scale) = pass.scroll_scale {
            item.scroll *= scale;
        }
        if needs_rebuild && !pass.layout_changed {
            item.fit_label(node, &mut self.shaper, self.viewport.unwrap().1);
        }
        let propagate = item.inherited_changed;
        if geometry_changed && !pass.layout_changed {
            pass.geometry_changed = true;
            let mut next = Some(node.id);
            while let Some(id) = next {
                if !self.refresh_bounds(id) {
                    break;
                }
                next = self.nodes[&id]
                    .parent
                    .filter(|parent| !self.nodes[parent].clips);
            }
        }
        propagate
    }

    fn update_geometry(&mut self) {
        for index in (0..self.order.len()).rev() {
            self.refresh_bounds(self.order[index]);
        }
        self.update_visible();
    }

    // Child bounds already include their local transforms. A clipping
    // container bounds its descendants regardless of their scroll offset.
    fn refresh_bounds(&mut self, id: NodeId) -> bool {
        let scale = self.viewport.unwrap().1;
        let item = &self.nodes[&id];
        let paint_bounds = item.local_paint_bounds(scale);
        let mut bounds = paint_bounds;
        if !item.clips {
            let mut child = item.index + 1;
            while child < item.subtree_end {
                let next = &self.nodes[&self.order[child]];
                bounds = bounds.union(next.subtree_bounds);
                child = next.subtree_end;
            }
        }
        let bounds = item.local_transform(scale).transform_rect_bbox(bounds);
        let item = self.nodes.get_mut(&id).unwrap();
        item.paint_bounds = paint_bounds;
        if bounds == item.subtree_bounds {
            return false;
        }
        item.subtree_bounds = bounds;
        true
    }

    // Offscreen rows do not maintain world geometry on every wheel event.
    // Focus reveal and captured pointers still need exact unculled coordinates.
    pub(super) fn world_transform(&self, item: &PaintedNode) -> Affine {
        if positive(item.clip) {
            return item.transform;
        }
        let mut transform = item.local_transform(self.viewport.unwrap().1);
        let mut parent = item.parent;
        while let Some(id) = parent {
            let ancestor = &self.nodes[&id];
            transform = Affine::translate(-ancestor.scroll) * transform;
            if positive(ancestor.clip) {
                return ancestor.transform * transform;
            }
            transform = ancestor.local_transform(self.viewport.unwrap().1) * transform;
            parent = ancestor.parent;
        }
        transform
    }

    pub(super) fn update_visible(&mut self) {
        let scale = self.viewport.unwrap().1;
        for id in self.visible.drain(..) {
            if let Some(item) = self.nodes.get_mut(&id) {
                item.clip = Rect::ZERO;
            }
        }
        let mut popups = Vec::new();
        let mut index = 0;
        while index < self.order.len() {
            let id = self.order[index];
            let current = &self.nodes[&id];
            let (base, clip, clip_parent) =
                current
                    .parent
                    .map_or((Affine::IDENTITY, self.bounds, None), |parent| {
                        let parent = &self.nodes[&parent];
                        let clip = if parent.clips {
                            parent.clip.intersect(parent.visual_rect)
                        } else {
                            parent.clip
                        };
                        (
                            parent.transform * Affine::translate(-parent.scroll),
                            clip,
                            if parent.clips {
                                current.parent
                            } else {
                                parent.clip_parent
                            },
                        )
                    });
            if !positive(clip)
                || !positive(
                    base.transform_rect_bbox(current.subtree_bounds)
                        .intersect(clip),
                )
            {
                index = current.subtree_end;
                continue;
            }
            index += 1;
            if current.popup {
                popups.push(self.visible.len());
            }
            self.visible.push(id);
            let transform = base * current.local_transform(scale);
            let item = self.nodes.get_mut(&id).unwrap();
            item.transform = transform;
            item.inverse = transform.inverse();
            item.visual_rect = transform.transform_rect_bbox(item.rect);
            item.clip = clip;
            if let Some(slot) = &item.asset {
                self.assets
                    .request_resolution(slot, content_rect(item, scale), transform);
            }
            item.clip_parent = clip_parent;
        }
        // Paint and hit-test floating controls last within their enclosing
        // clip, opacity group or portal layer. Leave layout and tab order alone.
        for start in popups.into_iter().rev() {
            let popup = &self.nodes[&self.visible[start]];
            let mut scope = popup;
            while let Some(parent) = scope.parent {
                scope = &self.nodes[&parent];
                if scope.clips || scope.style.opacity.is_some() || scope.stacking {
                    break;
                }
            }
            let tail = &mut self.visible[start..];
            let len = tail.partition_point(|id| self.nodes[id].index < popup.subtree_end);
            let end = len
                + tail[len..]
                    .iter()
                    .take_while(|id| {
                        let next = &self.nodes[id];
                        next.index < scope.subtree_end && !next.popup
                    })
                    .count();
            tail[..end].rotate_left(len);
        }
        self.assets.start_pending();
    }
}

impl PaintedNode {
    fn fit_label(&mut self, node: &Node, shaper: &mut super::Shaper, scale: f64) {
        let Some(label) = &mut self.label else { return };
        let content = content_rect_parts(self.rect, &self.style, scale);
        if !label.needs_fit(content, self.wrap) {
            return;
        }
        let actual_asset = self
            .asset
            .as_ref()
            .is_some_and(|slot| slot.ready().is_some());
        let value = ValueForText::new(node, actual_asset).map_or("", |v| v.value);
        // Editable text keeps all its indices even when visually clipped.
        let mut style = self.style.text;
        if node.kind == Kind::Input && style.wrap == TextWrap::Truncate {
            style.wrap = TextWrap::NoWrap;
        }
        label.fit(shaper, value, style, scale as f32, content, self.wrap);
        label.offset = super::text::frame(
            label.visible(),
            content,
            style,
            self.wrap,
            self.multiline,
            None,
        );
    }

    fn local_transform(&self, scale: f64) -> Affine {
        let style = &self.style;
        let translation = Vec2::new(
            f64::from(style.translate.0) * scale,
            f64::from(style.translate.1) * scale,
        );
        let mut transform = Affine::translate(self.location + translation);
        if style.rotate != 0.0 || style.scale.is_some() {
            let center = self.rect.center().to_vec2();
            transform = transform
                * Affine::translate(center)
                * Affine::rotate(f64::from(style.rotate).to_radians())
                * Affine::scale(f64::from(style.scale.unwrap_or(1.0)))
                * Affine::translate(-center);
        }
        transform
    }
}

fn tune_style(style: &mut Resolved, node: &Node, root: bool, shaper: &mut super::Shaper) {
    use parley::{BaseDirection, Language};

    if root || !node.attrs.locale.is_empty() {
        let locale = if node.attrs.locale.is_empty() {
            access::system_locale()
        } else {
            &node.attrs.locale
        };
        style.text.locale = Language::parse(locale).ok();
        style.rtl = access::is_rtl(locale);
        if style.rtl {
            style.text.base_direction = BaseDirection::Rtl;
        } else {
            style.text.base_direction = BaseDirection::Auto;
        }
    }
    match node.attrs.direction.as_str() {
        "ltr" => {
            style.rtl = false;
            style.text.base_direction = BaseDirection::Ltr;
        }
        "rtl" => {
            style.rtl = true;
            style.text.base_direction = BaseDirection::Rtl;
        }
        "auto" => {
            style.rtl = style
                .text
                .locale
                .is_some_and(|locale| access::is_rtl(locale.as_str()));
            style.text.base_direction = BaseDirection::Auto;
        }
        _ => {}
    }
    if style.rtl {
        style.text.align = match style.text.align {
            TextAlign::Left => TextAlign::Right,
            TextAlign::Right => TextAlign::Left,
            TextAlign::Center => TextAlign::Center,
        };
    }
    if !node.attrs.font.is_empty() {
        style.text.font = shaper.font(&node.attrs.font).or(style.text.font);
    }
    style.high_contrast = match node.attrs.contrast.as_str() {
        "high" => true,
        "normal" => false,
        _ if root => access::system_high_contrast(),
        _ => style.high_contrast,
    };
    if style.high_contrast {
        let surface = style.surface();
        let ink = style.ink.unwrap_or_else(|| contrast_ink(surface));
        if contrast(ink, surface) < 7.0 {
            style.ink = Some(contrast_ink(surface));
        }
        // Preserve the surface hue, but use a solid backing for readable
        // text when the gradient would move through a range of contrasts.
        if let Some(last) = style.gradient_end_surface
            && contrast(style.ink.unwrap_or(ink), last) < 7.0
        {
            style.gradient = None;
            style.bg = Some(surface);
        }
    }
}

fn flag(when: bool, mask: u8) -> u8 {
    if when { mask } else { 0 }
}

fn dimension<T: TaffyAuto + FromLength + FromPercent>(value: Dimension, zoom: f32) -> T {
    match value {
        Dimension::Auto => auto(),
        Dimension::Px(px) => length(px * zoom),
        Dimension::Percent(pct) => percent(pct),
    }
}

// Compare only the inputs consumed by flex_style. In particular, don't
// rebuild/allocate grid tracks in response to colors or other paint changes.
fn flex_like(a: &Resolved, b: &Resolved) -> bool {
    a.rtl == b.rtl
        && a.width == b.width
        && a.height == b.height
        && a.min_width == b.min_width
        && a.min_height == b.min_height
        && a.max_width == b.max_width
        && a.max_height == b.max_height
        && a.aspect == b.aspect
        && a.padding == b.padding
        && a.margin == b.margin
        && a.gap_x == b.gap_x
        && a.gap_y == b.gap_y
        && a.main == b.main
        && a.cross == b.cross
        && a.grow == b.grow
        && a.shrink == b.shrink
        && a.wrap == b.wrap
        && a.direction == b.direction
        && a.basis == b.basis
        && a.grid == b.grid
        && a.stack == b.stack
        && a.span == b.span
        && a.absolute == b.absolute
        && a.inset == b.inset
        && a.overflow == b.overflow
        && a.border == b.border
        && (a.text.wrap == TextWrap::Truncate) == (b.text.wrap == TextWrap::Truncate)
}

fn flex_style(
    node: &Node,
    style: &Resolved,
    zoom: f32,
    viewport: Option<Size<f32>>,
    stacking: bool,
) -> FlexStyle {
    let grid = style.grid != 0;
    let [top, right, bottom, left] = style.border_px(zoom).map(length);
    let p = style.padding;
    let m = style.margin;
    let root_scroll = viewport.is_some() && style.overflow != Overflow::Clip;
    let overflow = if root_scroll || style.overflow == Overflow::Scroll {
        FlexOverflow::Scroll
    } else if style.overflow == Overflow::Clip {
        FlexOverflow::Hidden
    } else {
        FlexOverflow::Visible
    };
    let cross = match style.cross {
        1 => AlignItems::START,
        2 => AlignItems::SAFE_CENTER,
        3 => AlignItems::END,
        4 => AlignItems::STRETCH,
        5 => AlignItems::BASELINE,
        _ if grid => AlignItems::STRETCH,
        _ => AlignItems::SAFE_CENTER,
    };
    let main = match style.main {
        1 => JustifyContent::START,
        2 => JustifyContent::SAFE_CENTER,
        3 => JustifyContent::END,
        4 => JustifyContent::SPACE_BETWEEN,
        5 => JustifyContent::SPACE_AROUND,
        _ if grid => JustifyContent::STRETCH,
        _ => JustifyContent::SAFE_CENTER,
    };
    let mut flex = FlexStyle {
        display: if grid { Display::Grid } else { Display::Flex },
        direction: if style.rtl {
            Direction::Rtl
        } else {
            Direction::Ltr
        },
        flex_direction: match style.direction {
            1 => FlexDirection::Row,
            2 => FlexDirection::Column,
            3 => FlexDirection::RowReverse,
            4 => FlexDirection::ColumnReverse,
            _ if node.kind == super::Kind::Row => FlexDirection::Row,
            _ => FlexDirection::Column,
        },
        flex_wrap: match style.wrap {
            1 => FlexWrap::Wrap,
            2 => FlexWrap::WrapReverse,
            _ => FlexWrap::NoWrap,
        },
        flex_basis: dimension(style.basis, zoom),
        flex_grow: style.grow,
        flex_shrink: style.shrink,
        align_items: cross,
        justify_items: cross,
        justify_content: main,
        position: if style.absolute {
            Position::Absolute
        } else {
            Position::Relative
        },
        overflow: FlexPoint {
            x: overflow,
            y: overflow,
        },
        size: viewport.map_or(
            Size {
                width: dimension(style.width, zoom),
                height: dimension(style.height, zoom),
            },
            |v| v.map(length),
        ),
        min_size: if viewport.is_some() {
            Size::auto()
        } else {
            Size {
                width: if style.text.wrap == TextWrap::Truncate
                    && style.min_width == Dimension::Auto
                {
                    length(0.0)
                } else {
                    dimension(style.min_width, zoom)
                },
                height: dimension(style.min_height, zoom),
            }
        },
        max_size: if viewport.is_some() {
            Size::auto()
        } else {
            Size {
                width: dimension(style.max_width, zoom),
                height: dimension(style.max_height, zoom),
            }
        },
        aspect_ratio: style.aspect,
        margin: FlexRect {
            top: length(m.top * zoom),
            right: length(m.right * zoom),
            bottom: length(m.bottom * zoom),
            left: length(m.left * zoom),
        },
        gap: Size {
            width: length(style.gap_x * zoom),
            height: length(style.gap_y * zoom),
        },
        padding: FlexRect {
            top: length(p.top * zoom),
            right: length(p.right * zoom),
            bottom: length(p.bottom * zoom),
            left: length(p.left * zoom),
        },
        border: FlexRect {
            top,
            right,
            bottom,
            left,
        },
        ..FlexStyle::default()
    };
    let [top, right, bottom, left] = style
        .inset
        .map(|value| value.map_or_else(auto, |px| length(px * zoom)));
    flex.inset = FlexRect {
        top,
        right,
        bottom,
        left,
    };
    if grid {
        flex.grid_template_columns = evenly_sized_tracks(style.grid);
        if style.stack {
            // The layers occupy the same cell. An auto row would grow to
            // fit a scroll pane's entire content instead of its viewport.
            flex.grid_template_rows = evenly_sized_tracks(1);
        }
    }
    if stacking && !style.absolute {
        let cell = || Line {
            start: line(1),
            end: line(2),
        };
        flex.grid_column = cell();
        flex.grid_row = cell();
    } else if style.span > 0 {
        flex.grid_column.end = span(style.span);
    }
    flex
}

#[test]
fn side_widths_affect_layout_but_focus_paint_does_not() {
    let mut raw = ui_bytecode::Style::default();
    let base = StyleRule::default();
    raw.property(base, "border_left", [3, 0, 0, 0]).unwrap();
    raw.property(base, "border_bottom", [-1, 0, 0, 0]).unwrap();
    let focus = base.and("focus_visible", 0).unwrap();
    raw.color_token(focus, "border", "danger").unwrap();
    raw.tint(focus, "ring", "focus_ring", 75, 2, 1).unwrap();
    let style = crate::app::style::Style::from(raw);
    let plain = style.resolve(None, 0, 400.0, false);
    let focused = style.resolve(None, StyleRule::FOCUS_VISIBLE, 400.0, false);
    assert!(flex_like(&plain, &focused));
    assert!(!flex_like(&plain, &Resolved::default()));
    assert!(focused.ring.is_some() && focused.focus_rule);
    for scale in [1.0, 1.25, 1.5, 2.0] {
        let content = content_rect_parts(Rect::new(0., 0., 40., 30.), &focused, scale);
        assert_eq!(content, Rect::new(3. * scale, 0., 40., 29.));
    }
}

pub(super) fn positive(rect: Rect) -> bool {
    rect.width() > 0.0 && rect.height() > 0.0
}

pub(super) fn hit_shape(item: &PaintedNode, point: Point, scale: f64) -> bool {
    use kurbo::Shape;
    let local = item.inverse * point;
    if item.style.radius != [0.0; 4] {
        item.rect
            .to_rounded_rect(item.style.radii(scale))
            .contains(local)
    } else {
        item.rect.contains(local)
    }
}
