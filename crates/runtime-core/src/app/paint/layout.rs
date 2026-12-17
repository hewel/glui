use std::{
    ops::{Range, RangeInclusive},
    rc::Rc,
};

use super::{Label, Slot};
use glui_bytecode::{Kind, StyleRule};
use kurbo::{Rect, Vec2};
use taffy::prelude::{AvailableSpace, Size, Style as FlexStyle};

use super::text::LabelSource;
use super::{Interaction, Node, NodeId, PaintedNode, Painter, Scene, ValueForText, focusable};
use crate::app::style::{InheritedKey, Overflow, Resolved, TextWrap};
use crate::app::{FastMap, MAX_NODES, Stage};

mod anchor;
pub(super) use anchor::Anchors;
#[cfg(test)]
pub use anchor::{AnchorDiagnostic, AnchorFailure};
mod geometry;
mod solver;
pub(super) use solver::SolverState;
mod style;

pub(super) use geometry::{content_rect, content_rect_parts, hit_shape, positive, try_inverse};
use style::{flex_like, flex_style, tune_style};

pub(super) fn wraps(node: &Node, style: &Resolved) -> bool {
    if node.kind == Kind::Input && node.attrs.mode != "multiline" {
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

#[derive(PartialEq, Eq, Hash)]
struct StyleKey {
    style: usize,
    inherited: InheritedKey,
    states: u8,
    kind: u8,
    stacking: bool,
    multiline: bool,
}

struct CachedStyle {
    resolved: Rc<Resolved>,
    inherited_key: InheritedKey,
    // Don't allocate grid tracks for paint-only changes.
    flex: Option<Rc<FlexStyle>>,
}

#[derive(Default)]
pub(super) struct StyleCache {
    #[cfg(test)]
    pub(super) disabled: bool,
    entries: FastMap<StyleKey, CachedStyle>,
    rules: FastMap<usize, (u8, Option<RangeInclusive<f64>>)>,
}

impl StyleCache {
    fn enabled(&self) -> bool {
        #[cfg(test)]
        if self.disabled {
            return false;
        }
        true
    }

    fn get_or_insert(
        &mut self,
        key: StyleKey,
        profile: &crate::app::FrameProfile,
        compute: impl FnOnce() -> Resolved,
    ) -> (
        Rc<Resolved>,
        InheritedKey,
        Option<&mut Option<Rc<FlexStyle>>>,
    ) {
        // Bound retained capacity without disabling hits on large scenes.
        let cached = if self.entries.len() < 512 {
            self.entries
                .entry(key)
                .and_modify(|_| profile.count(|c| c.style_cache_hits += 1))
                .or_insert_with(|| {
                    profile.count(|c| c.style_cache_misses += 1);
                    let (resolved, inherited_key) = compute().shared();
                    CachedStyle {
                        resolved,
                        inherited_key,
                        flex: None,
                    }
                })
        } else if let Some(entry) = self.entries.get_mut(&key) {
            profile.count(|c| c.style_cache_hits += 1);
            entry
        } else {
            profile.count(|c| {
                c.style_cache_misses += 1;
                c.style_cache_saturated += 1;
            });
            let (resolved, inherited_key) = compute().shared();
            return (resolved, inherited_key, None);
        };
        (
            Rc::clone(&cached.resolved),
            cached.inherited_key,
            Some(&mut cached.flex),
        )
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
    allow_sparse: bool,
    input_edit: Option<Slot>,
}

fn prepare_slots(slots: &mut Vec<Slot>, len: usize) {
    slots.clear();
    if slots.capacity() < len {
        slots.reserve_exact((len + len.div_ceil(16)).min(MAX_NODES));
    }
}

impl Painter {
    fn sync_tree(&mut self, scene: &Scene) -> bool {
        let _sync = self.profile().enter(Stage::TreeSync);
        let old_len = self.nodes.len();
        let final_len = scene.nodes.len();
        let cap_before = self.nodes.capacity();
        self.obsolete.clear();
        self.obsolete.extend(
            self.nodes
                .keys()
                .filter(|id| !scene.index.contains_key(id))
                .copied(),
        );
        let removed = self.obsolete.len();
        let kept = old_len - removed;
        let inserted = final_len - kept;
        let bulk = removed >= 512 && removed > 4 * kept;
        let reuse = !bulk && inserted != 0 && removed != 0;
        let scratch_len = if reuse {
            final_len.max(removed)
        } else {
            final_len
        };
        prepare_slots(&mut self.next_child_slots, scratch_len);
        if removed != 0 {
            let _teardown = self.profile().enter(Stage::TreeTeardown);
            self.animations.retain_scene(scene, &self.shaper.profile);
            if bulk {
                self.constrained.retain(|id| scene.index.contains_key(id));
                self.responsive.clear();
                self.nodes.retain_compact(|id, item| {
                    if !scene.index.contains_key(id) {
                        return false;
                    }
                    item.dirty = true;
                    item.parent_changed = true;
                    true
                });
            } else {
                for id in &self.obsolete {
                    let (hole, _) = self.nodes.remove(id).unwrap();
                    if reuse {
                        self.next_child_slots.push(hole);
                    }
                    self.responsive.remove(id);
                }
                self.constrained.retain(|id| self.nodes.contains_key(id));
            }
        }
        debug_assert_eq!(self.nodes.len(), kept);
        let cap_after_remove = self.nodes.capacity();
        self.nodes.reserve(inserted);
        if reuse {
            self.nodes.fill_holes(
                scene.nodes.iter().rev().map(|node| node.id),
                &mut self.next_child_slots,
            );
        }

        // Borrow the spare edge buffer for the new preorder. Keep the old
        // preorder intact until every survivor has checked its old slot.
        self.next_child_slots.clear();
        self.order.clear();
        self.order.reserve(final_len);
        self.invalidated.clear();
        let mut changed = removed != 0 || inserted != 0;
        for (index, node) in scene.nodes.iter().enumerate() {
            let slot = self.nodes.get_or_insert_with(node.id, PaintedNode::new);
            let parent = node.parent.map(|i| self.order[i]);
            let depth = node
                .parent
                .map_or(0, |i| self.nodes[self.next_child_slots[i]].depth + 1);
            let item = &mut self.nodes[slot];
            item.same_parent = item.kind.is_some() && item.parent == parent;
            item.parent_changed |= item.parent != parent;
            item.moved_or_new =
                item.kind.is_none() || item.parent_changed || self.order_slots[item.index] != slot;
            item.parent = parent;
            item.index = index;
            item.depth = depth;
            item.subtree_end = index + 1;
            self.order.push(node.id);
            self.next_child_slots.push(slot);
        }
        std::mem::swap(&mut self.order_slots, &mut self.next_child_slots);
        prepare_slots(&mut self.next_child_slots, final_len);
        debug_assert_eq!(self.nodes.len(), final_len);
        #[cfg(any(debug_assertions, test))]
        self.nodes.assert_consistent();

        // Children finish first. A replaced or relocated child can have
        // exactly the same numeric slot as the child it replaced. Old edges
        // are valid only for comparison, never for indexing the new store.
        for index in (0..final_len).rev() {
            let slot = self.order_slots[index];
            let item = &self.nodes[slot];
            let end = item.subtree_end;
            let start = self.next_child_slots.len();
            let mut child = index + 1;
            let mut direct_change = false;
            let mut dirty = item.moved_or_new || (removed != 0 && !item.solver.hoisted.is_empty());
            while child < end {
                let child_slot = self.order_slots[child];
                self.next_child_slots.push(child_slot);
                let entry = &self.nodes[child_slot];
                direct_change |= entry.moved_or_new;
                dirty |= entry.subtree_changed;
                child = entry.subtree_end;
            }
            let old_start = item.child_start as usize;
            let old = &self.child_slots[old_start..old_start + item.child_len as usize];
            let new = &self.next_child_slots[start..];
            if direct_change || old != new {
                dirty = true;
                self.shaper.profile.count(|c| {
                    c.children_detached += old.len() as u64;
                    c.children_attached += new.len() as u64;
                });
            }
            let item = &mut self.nodes[slot];
            item.child_start = start as u32;
            item.child_len = new.len() as u32;
            item.subtree_changed = dirty;
            if dirty {
                changed = true;
                item.solver.invalidate();
            }
            if let Some(parent) = scene.nodes[index].parent {
                let parent = &mut self.nodes[self.order_slots[parent]];
                parent.subtree_end = parent.subtree_end.max(end);
            }
        }
        std::mem::swap(&mut self.child_slots, &mut self.next_child_slots);

        let modal = scene
            .modal
            .map(|start| start..self.nodes[self.order_slots[start]].subtree_end);
        for &slot in &self.order_slots {
            let item = &self.nodes[slot];
            let blocked = item.disabled || modal.as_ref().is_some_and(|r| !r.contains(&item.index));
            if item.dirty
                || item.parent_changed
                || item.blocked != blocked
                || item.inert != scene.layers.inert(item.index)
                || item.outside_modal != scene.layers.outside_modal(item.index)
            {
                self.invalidated.push(item.index);
            }
        }
        self.profile().count(|c| {
            c.sync_live_before = old_len as u64;
            c.sync_removed = removed as u64;
            c.sync_reused = kept as u64;
            c.sync_inserted = inserted as u64;
            c.sync_peak_union = c.sync_peak_union.max((old_len + inserted) as u64);
            c.sync_peak_live = c.sync_peak_live.max(old_len.max(final_len) as u64);
            c.sync_cap_before = cap_before as u64;
            c.sync_cap_after_remove = cap_after_remove as u64;
            c.sync_cap_after_insert = self.nodes.capacity() as u64;
            c.sync_taffy_rebuilt += u64::from(bulk);
            c.nodes_created += inserted as u64;
            c.nodes_removed += removed as u64;
            c.sync_taffy_len = final_len as u64;
        });
        changed
    }

    pub(super) fn layout(&mut self, scene: &Scene, size: (u32, u32), scale: f64) {
        self.styles.entries.clear();
        self.styles.rules.clear();
        let structure_changed =
            std::mem::take(&mut self.structure_dirty) || self.viewport.is_none();
        let viewport_changed = self.viewport != Some((size, scale));
        let logical_width = f64::from(size.0) / scale;
        let resolve_all = std::mem::take(&mut self.system_style_changed)
            || self.viewport.is_none_or(|(_, old)| old != scale);
        let refresh_all = std::mem::take(&mut self.refresh_all) || resolve_all;
        #[cfg(test)]
        {
            self.refresh_visits = 0;
        }
        let width_changed = self.viewport.is_some_and(|(old, _)| old.0 != size.0);
        let previous = std::mem::replace(&mut self.styled_interaction, self.interaction);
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
            self.invalidated.clear();
        }
        let Some(&root) = self.order.first() else {
            self.visible.clear();
            self.anchors = Anchors::default();
            self.constrained.clear();
            self.anchor_reflow = false;
            return;
        };
        let refresh = self.profile().enter(Stage::Refresh);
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
            refresh_sources: structure_changed || refresh_all || !self.invalidated.is_empty(),
            resolve_all,
            layout_changed: tree_changed || viewport_changed,
            geometry_changed: self.modal != scene.modal,
            allow_sparse: !refresh_all
                && !tree_changed
                && !viewport_changed
                && self.constrained.is_empty()
                && !scene.has_anchors
                && self.anchors.is_empty(),
            input_edit: None,
        };
        self.modal = scene.modal;
        if refresh_all {
            for index in 0..scene.nodes.len() {
                self.refresh_node(index, scene, &mut pass, true);
            }
        } else {
            if viewport_changed {
                self.invalidated.push(0);
            }
            if width_changed {
                for (id, interval) in &self.responsive {
                    if !interval.contains(&logical_width) {
                        self.invalidated.push(self.nodes[id].index);
                    }
                }
            }
            self.apply_changes(scene, &mut pass, previous);
        }
        drop(refresh);
        self.animations.retain_flips(
            |id| {
                let item = &self.nodes[&id];
                let parent = item.parent?;
                (item.same_parent && self.nodes[&parent].flip_timing().is_some()).then_some(parent)
            },
            &self.shaper.profile,
        );
        if pass.refresh_sources {
            self.assets.trim();
            if scene.has_anchors || !self.anchors.is_empty() {
                let _geometry = self.profile().enter(Stage::Geometry);
                self.resolve_anchors(scene);
                pass.geometry_changed = true;
            }
        }
        let motion_layout = self.animations.needs_layout();
        pass.layout_changed |= motion_layout;
        pass.allow_sparse &= !motion_layout;
        if !pass.layout_changed {
            if pass.geometry_changed {
                self.update_visible(Some(scene));
            }
            self.assets.start_pending();
            return;
        }
        self.editor_dirty = true;
        let constraints = self.profile().enter(Stage::Style);
        // Only full layout measures natural sizes. Never carry the previous
        // viewport's cap into a new measurement, including after reparenting.
        for id in self.constrained.drain(..) {
            let slot = self.nodes.slot(&id).unwrap();
            let item = &mut self.nodes[slot];
            if let Some(anchor) = &mut item.anchor_attr {
                anchor.constrained = false;
                anchor.natural_height = None;
            }
            *Rc::make_mut(&mut item.flex) = flex_style(
                &scene.nodes[item.index],
                &item.style,
                zoom,
                (id == root).then_some(viewport),
                item.stacking,
            );
            self.nodes.mark_dirty_slot(slot, scene, &self.order_slots);
            self.shaper.profile.count(|c| c.styles_written += 1);
        }
        if motion_layout {
            let mut measure = false;
            for (&id, dirty) in &self.animations.dirty {
                if !dirty.layout {
                    continue;
                }
                let slot = self.nodes.slot(&id).unwrap();
                let item = &mut self.nodes[slot];
                let height = self.animations.collapse_height(id, &item.style);
                if let Some(h) = height.filter(|_| !dirty.measure) {
                    style::pin_height(Rc::make_mut(&mut item.flex), &item.style, h, zoom);
                } else {
                    measure |= dirty.measure;
                    *Rc::make_mut(&mut item.flex) = flex_style(
                        &scene.nodes[item.index],
                        &item.style,
                        zoom,
                        (id == root).then_some(viewport),
                        item.stacking,
                    );
                }
                self.nodes.mark_dirty_slot(slot, scene, &self.order_slots);
                self.shaper.profile.count(|c| c.styles_written += 1);
            }
            if measure {
                // Batch all opening panels into one private auto-height solve.
                // Only the second, pinned solve is projected into paint geometry.
                self.measure_tree(scene, viewport, zoom, None);
                self.animations.measure_opening(|id, h| {
                    let slot = self.nodes.slot(&id).unwrap();
                    let item = &mut self.nodes[slot];
                    let natural = item.solver.final_layout.size.height / zoom;
                    style::pin_height(Rc::make_mut(&mut item.flex), &item.style, h, zoom);
                    self.nodes.mark_dirty_slot(slot, scene, &self.order_slots);
                    self.shaper.profile.count(|c| c.styles_written += 1);
                    natural
                });
            }
        }
        drop(constraints);
        let candidate = pass
            .input_edit
            .filter(|_| pass.allow_sparse && !pass.geometry_changed);
        if let Some(slot) = self.measure_tree(scene, viewport, zoom, candidate) {
            // Only the input's overflow can differ. Its box and clipping are
            // unchanged and it has no scroll range or dependent overlays.
            let _geometry = self.profile().enter(Stage::Geometry);
            let parent_box = self.nodes[slot].parent.map(|parent| {
                let p = &self.nodes[&parent];
                (p.solver.unrounded_layout.size, p.solver.final_layout.size)
            });
            let item = &mut self.nodes[slot];
            let node = &scene.nodes[item.index];
            item.sync_geometry(
                node.id == root,
                self.bounds,
                scale,
                !node.text.is_empty(),
                parent_box,
            );
            item.fit_label(&mut self.shaper, scale);
            return;
        }
        self.constrain_overlays(scene, viewport, scale);
        let _geometry = self.profile().enter(Stage::Geometry);
        for (index, node) in scene.nodes.iter().enumerate() {
            let slot = self.order_slots[index];
            let parent = self.nodes.get_slot(slot, node.id).parent;
            let mut flip = None;
            let parent_box = parent.map(|id| {
                let p = &self.nodes[&id];
                flip = p.flip_timing().filter(|_| {
                    self.animations.allows_flip(id) && self.animations.allows_flip(node.id)
                });
                (p.solver.unrounded_layout.size, p.solver.final_layout.size)
            });
            let item = self.nodes.get_slot_mut(slot, node.id);
            // Only sync_geometry changes location. Snapshot in parent space so
            // scrolling and ancestor transforms never contribute to a reorder.
            let old = item.location;
            let first = flip.filter(|_| item.same_parent).map(|timing| {
                let (x, y) = self.animations.presented(node.id, &item.style).flip();
                (timing, old + Vec2::new(f64::from(x), f64::from(y)) * scale)
            });
            item.same_parent = true;
            item.sync_geometry(
                node.id == root,
                self.bounds,
                scale,
                !node.text.is_empty(),
                parent_box,
            );
            // An unrelated solve must not restart a running spring.
            if old != item.location
                && let Some((timing, first)) = first
            {
                self.animations.invert_flip(
                    node.id,
                    first - item.location,
                    scale,
                    timing,
                    &self.shaper.profile,
                );
            }
            if item.eager_fit() {
                item.fit_label(&mut self.shaper, scale);
            }
        }
        self.update_geometry(scene);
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
        let mut pending = indices.drain(..).peekable();
        while let Some(index) = pending.next() {
            let node = &scene.nodes[index];
            if !self.refresh_node(index, scene, pass, false) {
                continue;
            }
            // Preorder ensures any parent state change is applied before a
            // child candidate. Skip branches that override the inherited change.
            let mut at = index + 1;
            let end = self
                .nodes
                .get_slot(self.order_slots[index], node.id)
                .subtree_end;
            while at < end {
                let child = &scene.nodes[at];
                pending.next_if_eq(&at);
                if self.refresh_node(at, scene, pass, true) {
                    at += 1;
                } else {
                    at = self
                        .nodes
                        .get_slot(self.order_slots[at], child.id)
                        .subtree_end;
                }
            }
        }
        drop(pending);
        self.invalidated = indices;
    }

    fn refresh_node(
        &mut self,
        index: usize,
        scene: &Scene,
        pass: &mut LayoutPass,
        visited_parent: bool,
    ) -> bool {
        let node = &scene.nodes[index];
        self.profile().count(|c| c.refresh_visits += 1);
        #[cfg(test)]
        {
            self.refresh_visits += 1;
        }
        let slot = self.order_slots[index];
        let old = self.nodes.get_slot(slot, node.id);
        let parent = node.parent.map(|i| &self.nodes[self.order_slots[i]]);
        let parent_style = parent.map(|item| item.style.as_ref());
        let scope_changed = self
            .animations
            .sync_scope(node, node.parent.map(|i| scene.nodes[i].id));
        let stacking = parent_style.is_some_and(|style| style.stack);
        let inert = scene.layers.inert(index);
        let outside_modal = scene.layers.outside_modal(index);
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
        let crossed = !old.dirty
            && pass.viewport_changed
            && self
                .responsive
                .get(&node.id)
                .is_some_and(|range| !range.contains(&pass.logical_width));
        let state_mask = if old.dirty || crossed {
            let rules = || node.style.viewport_rules(pass.logical_width);
            let (mask, interval) = if node.style.responsive() && self.styles.enabled() {
                self.styles
                    .rules
                    .entry(node.style.identity())
                    .or_insert_with(rules)
                    .clone()
            } else {
                rules()
            };
            if let Some(interval) = interval {
                self.responsive.insert(node.id, interval);
            } else if !self.responsive.is_empty() {
                self.responsive.remove(&node.id);
            }
            mask
        } else {
            old.state_mask
        };
        let states = if state_mask == 0 {
            0
        } else {
            (if blocked || inert || outside_modal {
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
            || crossed
            || old.dirty
            || old.kind != Some(node.kind)
            || old.states != states
            || old.parent_changed
            || (visited_parent && parent.is_some_and(|item| item.inherited_changed));
        let asset_completed = old.asset.as_ref().is_some_and(|slot| slot.completed());
        let root_resized = node.id == pass.root && pass.viewport_changed;
        if !resolve
            && !scope_changed
            && pass.scroll_scale.is_none()
            && !root_resized
            && old.stacking == stacking
            && old.disabled == disabled
            && old.blocked == blocked
            && old.inert == inert
            && old.outside_modal == outside_modal
            && old.asset_completed == asset_completed
        {
            if old.inherited_changed {
                self.nodes.get_slot_mut(slot, node.id).inherited_changed = false;
            }
            return false;
        }
        let styling = self.profile().enter(Stage::Style);
        let profile = self.shaper.profile.clone();
        let mut compute = || {
            let mut style =
                node.style
                    .resolve(parent_style, states, pass.logical_width, self.system_dark);
            tune_style(
                &mut style,
                node,
                parent_style.is_none(),
                &mut self.shaper,
                self.system_high_contrast,
                &self.system_locale,
            );
            if node.attrs.anchor.is_some() {
                style.absolute = true;
                style.inset = [None; 4];
            }
            style
        };
        let multiline = node.kind == Kind::Input && node.attrs.mode == "multiline";
        let (resolved, inherited_key, cached_flex) = if !resolve {
            (None, old.inherited_key, None)
        } else if let Some(parent) = parent
            && node.attrs.locale.is_empty()
            && node.attrs.direction.is_empty()
            && node.attrs.font.is_empty()
            && node.attrs.contrast.is_empty()
            && node.attrs.anchor.is_none()
            && self.styles.enabled()
        {
            let key = StyleKey {
                style: node.style.identity(),
                inherited: parent.inherited_key,
                states,
                kind: node.kind as u8,
                stacking,
                multiline,
            };
            let (style, key, flex) = self.styles.get_or_insert(key, &profile, compute);
            (Some(style), key, flex)
        } else {
            let (style, key) = compute().shared();
            self.shaper.profile.count(|c| c.style_cache_bypasses += 1);
            (Some(style), key, None)
        };
        let item = self.nodes.get_slot_mut(slot, node.id);
        let is_new = item.kind.is_none();
        item.keyed_container = node.keyed_container;
        let parent_changed = std::mem::take(&mut item.parent_changed);
        let style = resolved.as_ref().unwrap_or(&item.style);
        let style_changed = is_new || (!Rc::ptr_eq(&item.style, style) && **style != *item.style);
        if (style_changed || scope_changed)
            && (style.motion.is_some() || item.style.motion.is_some())
        {
            self.animations.sync_layout_motion(
                node.id,
                (!is_new).then_some(&item.style),
                style,
                (item.rect.height() * pass.scroll_scale.unwrap_or(1.)) as f32 / pass.zoom,
                &profile,
            );
        }
        if scope_changed {
            self.animations.change_scope(
                node.id,
                (!is_new).then_some(&item.style),
                style,
                &profile,
            );
        } else if is_new {
            self.animations.mount(node.id, style, &profile);
        } else if style_changed {
            self.animations
                .reconcile(node.id, &item.style, style, &profile);
        }
        if resolve {
            self.shaper.profile.count(|c| {
                c.nodes_styled += 1;
                c.nodes_style_changed += u64::from(style_changed);
            });
        }
        // Stacking changes direct children's placement, not their inherited styles.
        let stack_changed = !is_new && style_changed && item.style.stack != style.stack;
        item.inherited_changed = !is_new
            && (disabled != item.disabled || (style_changed && !item.style.inherits_like(style)));
        item.states = states;
        item.state_mask = state_mask;
        let anchored = node.attrs.anchor.is_some();
        if pass.refresh_sources {
            let backdrop = anchored && node.attrs.anchor_backdrop;
            let old = item.anchor_attr.as_deref();
            if old.map(|a| &a.spec) != node.attrs.anchor.as_ref()
                || old.is_some_and(|a| {
                    a.width != node.attrs.anchor_width
                        || a.max_available_height != node.attrs.anchor_max_available_height
                })
                || item.anchor_backdrop != backdrop
            {
                item.anchor_attr = node.attrs.anchor.clone().map(|spec| {
                    Box::new(super::AnchorState {
                        spec,
                        width: node.attrs.anchor_width,
                        max_available_height: node.attrs.anchor_max_available_height,
                        constrained: false,
                        natural_height: None,
                    })
                });
                item.anchor_backdrop = backdrop;
                pass.layout_changed = true;
            }
        }
        let popup = !anchored
            && style.absolute
            && matches!(node.attrs.role.as_str(), "listbox" | "tooltip");
        pass.geometry_changed |= item.popup != popup
            || (!is_new && item.style.opacity.is_some() != style.opacity.is_some());
        item.popup = popup;
        let needs_flex = is_new
            || parent_changed
            || pass.scroll_scale.is_some()
            || root_resized
            || item.kind != Some(node.kind)
            || item.stacking != stacking
            || item.multiline != multiline
            || (style_changed && !flex_like(&item.style, style));
        let blocked_changed = item.blocked != blocked;
        let geometry_changed = !is_new
            && style_changed
            && (item.style.shadows != style.shadows
                || item.style.ring != style.ring
                || item.style.translate != style.translate
                || item.style.translate_percent != style.translate_percent
                || item.style.rotate != style.rotate
                || item.style.scale != style.scale
                || item.style.origin() != style.origin());
        item.disabled = disabled;
        item.blocked = blocked;
        item.inert = inert;
        item.outside_modal = outside_modal;
        item.interactive = !blocked
            && !inert
            && !outside_modal
            && (node.kind == Kind::Surface
                || focusable(node)
                || (anchored && node.attrs.role == "tooltip"));
        item.selectable = node.selectable();
        item.stacking = stacking;
        drop(styling);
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
        let dirty = std::mem::take(&mut item.dirty);
        let content_changed = std::mem::take(&mut item.content_dirty);
        let kind_changed = item.kind != Some(node.kind);
        item.kind = Some(node.kind);
        // Empty text and inputs still have line metrics. Images can switch
        // between a measured asset and a fallback label as loading completes.
        let measurable = !item.label.is_none()
            || matches!(node.kind, Kind::Text | Kind::Button | Kind::Input)
            || item.asset.is_some()
            || asset_changed;
        let metrics_changed = measurable
            && (content_changed
                || item.multiline != multiline
                || asset_changed
                || pass.scroll_scale.is_some()
                || kind_changed
                || (node.attrs.a11y_private && matches!(item.label, Label::Compact(_)))
                || (style_changed && item.style.text != style.text));
        let compact = !item.interactive && !node.attrs.selectable && node.attrs.spans.is_empty();
        if !metrics_changed && !compact {
            item.label.realize();
        }
        let mut brushes_changed = false;
        let mut span_metrics_changed = false;
        if measurable
            && !metrics_changed
            && (dirty || style_changed)
            && let Label::Realized(label) = &mut item.label
        {
            let _build = self.shaper.profile.enter(Stage::TextBuild);
            (span_metrics_changed, brushes_changed) =
                label.set_spans(&node.attrs.spans, style, &node.text);
        }
        let needs_rebuild = metrics_changed || span_metrics_changed || brushes_changed;
        if !is_new && (blocked_changed || style_changed || needs_rebuild) {
            *item.fragment.get_mut() = None;
        }
        let mut intrinsic_changed = false;
        if needs_rebuild {
            let _build = self.shaper.profile.enter(Stage::TextBuild);
            let wrap = wraps(node, style);
            // Without wrapping the measured size is independent of the parent
            // constraints. Equal metrics leave all of Taffy's cached answers valid.
            let brush_only = !metrics_changed && !span_metrics_changed;
            let old_size = if !brush_only
                && !pass.layout_changed
                && !wrap
                && !item.wrap
                && !asset_changed
                && !kind_changed
            {
                (!item.label.is_none()).then(|| {
                    item.label.measure(
                        None,
                        AvailableSpace::MaxContent,
                        false,
                        pass.zoom,
                        node.kind == Kind::Input,
                        &self.shaper.profile,
                    )
                })
            } else {
                None
            };
            item.wrap = wrap;
            item.multiline = multiline;
            let had_intrinsic = !item.label.is_none() || item.asset.is_some() || asset_changed;
            let is_asset = item
                .asset
                .as_ref()
                .is_some_and(|slot| slot.ready().is_some());
            if let Some(value) = ValueForText::new(node, is_asset) {
                item.label.rebuild(
                    &mut self.shaper,
                    value,
                    style,
                    pass.zoom,
                    if node.kind == Kind::Input {
                        LabelSource::Input
                    } else if node.attrs.a11y_private {
                        LabelSource::Private
                    } else {
                        LabelSource::Cacheable
                    },
                    metrics_changed.then_some(node.attrs.spans.as_str()),
                    compact && !positive(item.clip),
                );
            } else {
                item.label = Label::None;
            }
            // Refit new brushes at the existing content rect below. Even for
            // wrapping labels, all cached Taffy measurements are still valid.
            if brush_only {
                self.editor_dirty |= node.kind == Kind::Input;
            } else if let Some(old) = old_size
                && !item.label.is_none()
                && old
                    == item.label.measure(
                        None,
                        AvailableSpace::MaxContent,
                        false,
                        pass.zoom,
                        node.kind == Kind::Input,
                        &self.shaper.profile,
                    )
            {
                self.editor_dirty = true;
            } else if had_intrinsic || !item.label.is_none() {
                intrinsic_changed = true;
            }
        }
        if let Some(style) = resolved {
            item.style = style;
            item.inherited_key = inherited_key;
        }
        let mut style_written = false;
        if needs_flex {
            let _style = self.shaper.profile.enter(Stage::Style);
            if self
                .animations
                .collapse_height(node.id, &item.style)
                .is_some()
            {
                self.animations.dirty.entry(node.id).or_default().layout = true;
            }
            let build = || {
                flex_style(
                    node,
                    &item.style,
                    pass.zoom,
                    (node.id == pass.root).then_some(pass.viewport),
                    stacking,
                )
            };
            let flex = match cached_flex {
                Some(slot) => Rc::clone(slot.get_or_insert_with(|| Rc::new(build()))),
                None => Rc::new(build()),
            };
            if !Rc::ptr_eq(&item.flex, &flex) && *item.flex != *flex {
                item.flex = flex;
                self.shaper.profile.count(|c| c.styles_written += 1);
                style_written = true;
            }
        }
        if pass.allow_sparse {
            if style_changed || style_written || asset_changed || kind_changed || blocked_changed {
                pass.allow_sparse = false;
            } else if needs_rebuild {
                // A second rebuild may still need fitting even with equal metrics.
                pass.allow_sparse = !pass.layout_changed
                    && intrinsic_changed
                    && content_changed
                    && node.kind == Kind::Input
                    && !item.wrap
                    && !item.multiline
                    && !item.scroll_enabled;
                pass.input_edit = pass.allow_sparse.then_some(slot);
            }
        }
        pass.layout_changed |= style_written || intrinsic_changed;
        if let Some(scale) = pass.scroll_scale {
            item.scroll *= scale;
        }
        if !pass.layout_changed && (item.eager_fit() || (needs_rebuild && positive(item.clip))) {
            item.fit_label(&mut self.shaper, self.viewport.unwrap().1);
        }
        let propagate = scope_changed || item.inherited_changed || stack_changed;
        if !is_new && (style_written || intrinsic_changed) {
            self.nodes.mark_dirty_slot(slot, scene, &self.order_slots);
            if !style_written {
                self.shaper.profile.count(|c| c.explicit_dirty_marks += 1);
            }
        }
        pass.geometry_changed |= geometry_changed;
        if geometry_changed && !pass.layout_changed {
            let _geometry = self.profile().enter(Stage::Geometry);
            let mut current = self.nodes.get_slot(slot, node.id);
            while let Some(parent) = self.refresh_bounds(current) {
                current = &self.nodes[&parent];
                if current.clips {
                    break;
                }
            }
        }
        propagate
    }
}

// Taffy rounds the overflow rect and bordered viewport separately. Only
// expose a scroll range when content exceeds the viewport by over half a pixel.
fn scroll_extent(rounded: f32, unrounded: f32) -> f64 {
    if unrounded <= 0.5 {
        0.0
    } else if rounded > 0.0 {
        f64::from(rounded)
    } else {
        f64::from(unrounded)
    }
}

// Keep subpixel optical alignment for inset non-tiling leaves (circles, pills,
// swatches, and vector/image icons) so odd/even physical-pixel parity at
// fractional DPI cannot skew centered indicators by 1px.
fn subpixel_axis(
    unrounded_pos: f32,
    unrounded_size: f32,
    final_pos: f32,
    final_size: f32,
    parent_unrounded: f32,
    parent_final: f32,
) -> (f64, f64) {
    let slack = f64::from(parent_unrounded - unrounded_size);
    if slack <= 1e-3 {
        return (f64::from(final_pos), f64::from(final_size));
    }
    let ratio = (f64::from(unrounded_pos) / slack).clamp(0.0, 1.0);
    let pos = f64::from(unrounded_pos) + ratio * f64::from(parent_final - parent_unrounded);
    (pos, f64::from(unrounded_size))
}

impl PaintedNode {
    fn flip_timing(&self) -> Option<glui_bytecode::TimingSpec> {
        if !self.keyed_container {
            return None;
        }
        self.style.flip().filter(|timing| timing.duration_ms() != 0)
    }

    pub(super) fn sync_geometry(
        &mut self,
        root: bool,
        bounds: Rect,
        scale: f64,
        has_text: bool,
        parent_box: Option<(taffy::Size<f32>, taffy::Size<f32>)>,
    ) {
        self.clips = root || self.style.overflow != Overflow::Visible;
        let layout = &self.solver.final_layout;
        let unrounded = &self.solver.unrounded_layout;
        let (location, rect) = if self.anchor_backdrop {
            (
                Vec2::new(f64::from(layout.location.x), f64::from(layout.location.y)),
                bounds,
            )
        } else if let Some((parent_unrounded, parent_final)) = parent_box
            .filter(|_| !root && !self.clips && !has_text && self.subtree_end == self.index + 1)
            .filter(|_| {
                let uw = f64::from(unrounded.size.width);
                let uh = f64::from(unrounded.size.height);
                if uw <= 0.0 || uh <= 0.0 {
                    return false;
                }
                let no_border = self.style.border == [0.0; 4];
                let pure_asset = self.asset.is_some()
                    && no_border
                    && self.style.bg.is_none()
                    && self.style.gradient.is_none();
                let borderless_rounded = no_border
                    && (self.style.bg.is_some() || self.style.gradient.is_some())
                    && self.style.radius.iter().all(|&r| r > 0.0);
                let min_side = uw.min(uh);
                let bordered_circle = (uw - uh).abs() <= 1e-3
                    && self
                        .style
                        .radius
                        .iter()
                        .all(|&r| f64::from(r) * scale * 2.0 >= min_side - 1e-3);
                pure_asset || borderless_rounded || bordered_circle
            })
        {
            let (x, w) = subpixel_axis(
                unrounded.location.x,
                unrounded.size.width,
                layout.location.x,
                layout.size.width,
                parent_unrounded.width,
                parent_final.width,
            );
            let (y, h) = subpixel_axis(
                unrounded.location.y,
                unrounded.size.height,
                layout.location.y,
                layout.size.height,
                parent_unrounded.height,
                parent_final.height,
            );
            (Vec2::new(x, y), Rect::new(0.0, 0.0, w, h))
        } else {
            (
                Vec2::new(f64::from(layout.location.x), f64::from(layout.location.y)),
                Rect::new(
                    0.0,
                    0.0,
                    f64::from(layout.size.width),
                    f64::from(layout.size.height),
                ),
            )
        };
        self.location = location;
        if self.rect != rect {
            self.rect = rect;
            *self.fragment.get_mut() = None;
        }
        let was_scrollable = self.scroll_enabled;
        self.scroll_enabled = self.style.overflow == Overflow::Scroll
            || (root && self.style.overflow != Overflow::Clip);
        if self.scroll_enabled {
            let unrounded = &self.solver.unrounded_layout;
            let reversed = layout.scrollable_overflow_rect.is_reversed();
            let width = scroll_extent(layout.scroll_width(), unrounded.scroll_width());
            let height = scroll_extent(layout.scroll_height(), unrounded.scroll_height());
            let overflow = Vec2::new(
                if reversed.x { -width } else { width },
                if reversed.y { -height } else { height },
            );
            self.scroll_min = Vec2::new(overflow.x.min(0.0), overflow.y.min(0.0));
            self.scroll_max = Vec2::new(overflow.x.max(0.0), overflow.y.max(0.0));
            // Available-height overlays clamp once their trigger has world geometry.
            if self.scroll != Vec2::ZERO
                && (self.anchor_backdrop
                    || !self
                        .anchor_attr
                        .as_ref()
                        .is_some_and(|a| a.max_available_height))
            {
                self.clamp_scroll();
            }
        } else if was_scrollable {
            self.scroll_min = Vec2::ZERO;
            self.scroll_max = Vec2::ZERO;
            self.scroll = Vec2::ZERO;
        }
    }
}

fn flag(when: bool, mask: u8) -> u8 {
    if when { mask } else { 0 }
}
