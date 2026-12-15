use std::{
    ops::{Range, RangeInclusive},
    rc::Rc,
};

use glui_bytecode::{Kind, StyleRule};
use kurbo::{Rect, Vec2};
use taffy::{
    compute::compute_leaf_layout,
    prelude::{AvailableSpace, Size, Style as FlexStyle, TraversePartialTree},
};

use super::text::LabelSource;
use super::{Interaction, Node, NodeId, PaintedNode, Painter, Scene, ValueForText, focusable};
use crate::app::style::{InheritedKey, Overflow, Resolved, TextWrap};
use crate::app::{FastMap, MAX_NODES, Stage};

mod anchor;
pub(super) use anchor::Anchors;
#[cfg(test)]
pub(in crate::app) use anchor::{AnchorDiagnostic, AnchorFailure};
mod geometry;
mod style;

pub(super) use geometry::{content_rect, content_rect_parts, hit_shape, positive};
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
}

struct CachedStyle {
    resolved: Rc<Resolved>,
    inherited_key: InheritedKey,
    // Don't allocate grid tracks for paint-only changes.
    flex: Option<FlexStyle>,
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
    ) -> (Rc<Resolved>, InheritedKey, Option<&mut Option<FlexStyle>>) {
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
}

pub(super) fn taffy_target_capacity(live: usize) -> usize {
    // SlotMap reserves its sentinel separately.
    live.saturating_add(live.div_ceil(16)).clamp(16, MAX_NODES)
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
        let grow = final_len > self.tree_capacity
            && (self.nodes.is_empty() || bulk || (final_len >= 512 && 4 * kept < final_len));
        let rebuild = bulk || (grow && old_len != 0);
        if grow || removed != 0 {
            let _teardown = (old_len != 0).then(|| self.profile().enter(Stage::TreeTeardown));
            if grow {
                self.tree_capacity = taffy_target_capacity(final_len);
                self.tree = super::TaffyTree::with_capacity(self.tree_capacity);
            } else if bulk {
                self.tree.clear();
            }
            if rebuild {
                self.rebuild_survivors(scene);
            } else if removed != 0 {
                self.remove_obsolete();
            }
        }
        debug_assert_eq!(self.nodes.len(), kept);
        let cap_after_remove = self.nodes.capacity();
        self.nodes.reserve(inserted);

        // Queued offsets are stale; dirty flags belong to stable IDs. Rebuild
        // the queue in new preorder while synchronizing the tree.
        // Parent links form the stack of open subtrees. Close each once,
        // rather than walking the entire tree backwards to propagate ends.
        let mut open: Option<NodeId> = None;
        let mut depth = 0;
        self.invalidated.clear();
        for (index, node) in scene.nodes.iter().enumerate() {
            let parent = node.parent.map(|index| scene.nodes[index].id);
            while open != parent {
                let item = self
                    .nodes
                    .get_mut(&open.expect("preorder ancestor"))
                    .unwrap();
                item.subtree_end = index;
                open = item.parent;
                depth -= 1;
            }
            let item = self.nodes.get_or_insert_with(node.id, || {
                self.shaper.profile.count(|c| c.nodes_created += 1);
                #[cfg(test)]
                {
                    self.taffy_creations += 1;
                }
                PaintedNode::new(
                    self.tree
                        .new_leaf_with_context(FlexStyle::default(), node.id)
                        .unwrap(),
                )
            });
            item.children.clear();
            item.depth = depth;
            item.subtree_end = if scene
                .nodes
                .get(index + 1)
                .is_some_and(|n| n.parent == Some(index))
            {
                open = Some(node.id);
                depth += 1;
                scene.nodes.len()
            } else {
                index + 1
            };
            item.parent_changed |= item.parent != parent;
            item.parent = parent;
            item.index = index;
            let id = item.taffy;
            if let Some(parent) = parent {
                self.nodes.get_mut(&parent).unwrap().children.push(id);
            }
        }
        debug_assert_eq!(self.nodes.len(), final_len);
        #[cfg(any(debug_assertions, test))]
        self.nodes.assert_consistent();
        debug_assert_eq!(self.tree.total_node_count(), final_len);
        self.tree_capacity = self.tree_capacity.max(final_len);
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
            c.sync_taffy_rebuilt += u64::from(rebuild);
            c.nodes_removed += removed as u64;
            c.sync_taffy_len = self.tree.total_node_count() as u64;
        });

        // Teardown may already have detached a surviving parent's last child.
        let membership_changed = removed != 0 || inserted != 0 || rebuild;
        let mut changed = membership_changed
            || self.order.first().copied() != scene.nodes.first().map(|node| node.id);
        if !rebuild {
            changed |= self.detach_changed_children();
        }
        self.order.clear();
        self.order_slots.clear();
        self.order_slots.reserve(final_len);
        let modal = scene
            .modal
            .map(|start| start..self.nodes[&scene.nodes[start].id].subtree_end);
        for node in &scene.nodes {
            let slot = self.nodes.slot(&node.id).unwrap();
            self.order.push(node.id);
            self.order_slots.push(slot);
            let item = self.nodes.get_slot(slot, node.id);
            // A modal can block an otherwise untouched sibling subtree.
            let blocked = item.disabled || modal.as_ref().is_some_and(|r| !r.contains(&item.index));
            if item.dirty || item.parent_changed || item.blocked != blocked {
                self.invalidated.push(item.index);
            }
            if !item.children.is_empty() && self.tree.child_count(item.taffy) == 0 {
                self.tree.set_children(item.taffy, &item.children).unwrap();
                self.profile()
                    .count(|c| c.children_attached += item.children.len() as u64);
                changed = true;
            }
        }
        if membership_changed {
            debug_assert!(changed, "layout must rebuild visible slots");
        }
        changed
    }

    fn rebuild_survivors(&mut self, scene: &Scene) {
        self.constrained.clear();
        self.responsive.clear();
        self.nodes.retain_compact(|id, item| {
            if !scene.index.contains_key(id) {
                return false;
            }
            item.taffy = self
                .tree
                .new_leaf_with_context(FlexStyle::default(), *id)
                .unwrap();
            #[cfg(test)]
            {
                self.taffy_creations += 1;
            }
            // Reinstall flex and inheritance without discarding content caches.
            item.dirty = true;
            item.parent_changed = true;
            true
        });
    }

    fn remove_obsolete(&mut self) {
        // Sever both sides before freeing any handles. Per-child removal
        // otherwise repeatedly scans and shifts the same sibling list.
        for &id in &self.obsolete {
            let item = &self.nodes[&id];
            let parent = item.parent.and_then(|id| self.nodes.get(&id));
            for node in parent.into_iter().chain([item]) {
                let len = self.tree.child_count(node.taffy);
                if len != 0 {
                    self.tree.set_children(node.taffy, &[]).unwrap();
                    self.profile().count(|c| c.children_detached += len as u64);
                }
            }
        }
        for id in &self.obsolete {
            let item = self.nodes.remove(id).unwrap();
            self.tree.remove(item.taffy).unwrap();
            self.responsive.remove(id);
        }
        self.constrained.retain(|id| self.nodes.contains_key(id));
    }

    fn detach_changed_children(&mut self) -> bool {
        let mut changed = false;
        // Finish every detach before attaching anything: surviving parents
        // can exchange children or even reverse their ancestor relationship.
        for item in self.nodes.values() {
            let id = item.taffy;
            let old_len = self.tree.child_count(id);
            if old_len != 0
                && (old_len != item.children.len()
                    || item.children.iter().enumerate().any(|(index, &child)| {
                        self.tree.child_at_index(id, index).unwrap() != child
                    }))
            {
                self.tree.set_children(id, &[]).unwrap();
                self.profile()
                    .count(|c| c.children_detached += old_len as u64);
                changed = true;
            }
        }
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
        };
        self.modal = scene.modal;
        if refresh_all {
            for (index, node) in scene.nodes.iter().enumerate() {
                self.refresh_node(index, node, &mut pass, true);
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
        if pass.refresh_sources {
            self.assets.trim();
            if scene.has_anchors || !self.anchors.is_empty() {
                let _geometry = self.profile().enter(Stage::Geometry);
                self.resolve_anchors(scene);
                pass.geometry_changed = true;
            }
        }
        if !pass.layout_changed {
            if pass.geometry_changed {
                self.update_visible();
            }
            self.assets.start_pending();
            return;
        }
        self.editor_dirty = true;
        let constraints = self.profile().enter(Stage::Style);
        // Only full layout measures natural sizes. Never carry the previous
        // viewport's cap into a new measurement, including after reparenting.
        for id in self.constrained.drain(..) {
            if let Some(item) = self.nodes.get(&id) {
                let flex = flex_style(
                    &scene.nodes[item.index],
                    &item.style,
                    zoom,
                    (id == root).then_some(viewport),
                    item.stacking,
                );
                self.tree.set_style(item.taffy, flex).unwrap();
                self.shaper.profile.count(|c| c.styles_written += 1);
            }
        }
        drop(constraints);
        self.measure_tree(root, viewport, zoom);
        if self.constrain_overlays(scale) {
            self.profile().count(|c| c.anchor_second_passes += 1);
            self.measure_tree(root, viewport, zoom);
        }
        let _geometry = self.profile().enter(Stage::Geometry);
        for (index, node) in scene.nodes.iter().enumerate() {
            let item = self.nodes.get_slot_mut(self.order_slots[index], node.id);
            let layout = self.tree.layout(item.taffy).unwrap();
            item.location = Vec2::new(f64::from(layout.location.x), f64::from(layout.location.y));
            // A dismissal shield follows its anchor's visibility, not its
            // dimensions. Keep it out of the trigger's scrollable overflow.
            let rect = if item.anchor_backdrop {
                self.bounds
            } else {
                Rect::new(
                    0.0,
                    0.0,
                    f64::from(layout.size.width),
                    f64::from(layout.size.height),
                )
            };
            if item.rect != rect {
                item.rect = rect;
                *item.fragment.get_mut() = None;
            }
            item.clips = node.id == root || item.style.overflow != Overflow::Visible;
            let was_scrollable = item.scroll_enabled;
            item.scroll_enabled = item.style.overflow == Overflow::Scroll
                || (node.id == root && item.style.overflow != Overflow::Clip);
            if item.scroll_enabled {
                let reversed = layout.scrollable_overflow_rect.is_reversed();
                let overflow = Vec2::new(
                    f64::from(layout.scroll_width().max(0.0)) * if reversed.x { -1.0 } else { 1.0 },
                    f64::from(layout.scroll_height().max(0.0))
                        * if reversed.y { -1.0 } else { 1.0 },
                );
                item.scroll_min = Vec2::new(overflow.x.min(0.0), overflow.y.min(0.0));
                item.scroll_max = Vec2::new(overflow.x.max(0.0), overflow.y.max(0.0));
                if item.scroll != Vec2::ZERO {
                    item.clamp_scroll();
                }
            } else if was_scrollable {
                item.scroll_min = Vec2::ZERO;
                item.scroll_max = Vec2::ZERO;
                item.scroll = Vec2::ZERO;
            }
            if item.eager_fit() {
                item.fit_label(&mut self.shaper, scale);
            }
        }
        self.update_geometry();
    }

    fn measure_tree(&mut self, root: NodeId, viewport: Size<f32>, zoom: f32) {
        #[cfg(test)]
        {
            self.layout_runs += 1;
        }
        let _solver = self.profile().enter(Stage::Taffy);
        self.profile().count(|c| c.taffy_solves += 1);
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
                                let _measure = self.shaper.profile.enter(Stage::TextMeasure);
                                return label.measure(
                                    known.width,
                                    available.width,
                                    item.wrap,
                                    zoom,
                                    item.kind == Some(Kind::Input),
                                    &self.shaper.profile,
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
            if !self.refresh_node(index, node, pass, false) {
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
                if self.refresh_node(at, child, pass, true) {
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
        node: &Node,
        pass: &mut LayoutPass,
        visited_parent: bool,
    ) -> bool {
        self.profile().count(|c| c.refresh_visits += 1);
        #[cfg(test)]
        {
            self.refresh_visits += 1;
        }
        let slot = self.order_slots[index];
        let old = self.nodes.get_slot(slot, node.id);
        let parent = old.parent.map(|id| &self.nodes[&id]);
        let parent_style = parent.map(|item| item.style.as_ref());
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
            || crossed
            || old.dirty
            || old.kind != Some(node.kind)
            || old.states != states
            || old.parent_changed
            || (visited_parent && parent.is_some_and(|item| item.inherited_changed));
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
        let parent_changed = std::mem::take(&mut item.parent_changed);
        let style = resolved.as_ref().unwrap_or(&item.style);
        let style_changed = is_new || (!Rc::ptr_eq(&item.style, style) && **style != *item.style);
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
            if item.anchor_attr.as_deref() != node.attrs.anchor.as_ref() {
                item.anchor_attr = node.attrs.anchor.clone().map(Box::new);
                pass.layout_changed = true;
            }
            if item.anchor_backdrop != backdrop {
                item.anchor_backdrop = backdrop;
                pass.layout_changed = true;
            }
        }
        let popup = !anchored
            && style.absolute
            && matches!(node.attrs.role.as_str(), "listbox" | "tooltip");
        pass.geometry_changed |= item.popup != popup;
        item.popup = popup;
        let needs_flex = is_new
            || parent_changed
            || pass.scroll_scale.is_some()
            || root_resized
            || item.kind != Some(node.kind)
            || item.stacking != stacking
            || (style_changed && !flex_like(&item.style, style));
        let blocked_changed = item.blocked != blocked;
        let geometry_changed = !is_new
            && style_changed
            && (item.style.shadows != style.shadows
                || item.style.ring != style.ring
                || item.style.translate != style.translate
                || item.style.rotate != style.rotate
                || item.style.scale != style.scale);
        item.disabled = disabled;
        item.blocked = blocked;
        item.interactive =
            !blocked && (focusable(node) || (anchored && node.attrs.role == "tooltip"));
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
        let measurable = item.label.is_some()
            || matches!(node.kind, Kind::Text | Kind::Button | Kind::Input)
            || item.asset.is_some()
            || asset_changed;
        let metrics_changed = measurable
            && (content_changed
                || asset_changed
                || pass.scroll_scale.is_some()
                || kind_changed
                || (style_changed && item.style.text != style.text));
        let mut brushes_changed = false;
        let mut span_metrics_changed = false;
        if measurable
            && !metrics_changed
            && (dirty || style_changed)
            && let Some(label) = &mut item.label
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
                item.label.as_mut().map(|label| {
                    label.measure(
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
            item.multiline = node.attrs.mode == "multiline";
            let had_intrinsic = item.label.is_some() || item.asset.is_some() || asset_changed;
            let is_asset = item
                .asset
                .as_ref()
                .is_some_and(|slot| slot.ready().is_some());
            if let Some(value) = ValueForText::new(node, is_asset) {
                let label = item.label.get_or_insert_with(Box::default);
                if metrics_changed {
                    label.set_spans(&node.attrs.spans, style, value.value);
                }
                label.rebuild(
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
                );
            } else {
                item.label = None;
            }
            // Refit new brushes at the existing content rect below. Even for
            // wrapping labels, all cached Taffy measurements are still valid.
            if brush_only {
                self.editor_dirty |= node.kind == Kind::Input;
            } else if let (Some(old), Some(label)) = (old_size, &mut item.label)
                && old
                    == label.measure(
                        None,
                        AvailableSpace::MaxContent,
                        false,
                        pass.zoom,
                        node.kind == Kind::Input,
                        &self.shaper.profile,
                    )
            {
                self.editor_dirty = true;
            } else if had_intrinsic || item.label.is_some() {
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
                Some(slot) => slot.get_or_insert_with(build).clone(),
                None => build(),
            };
            if is_new || self.tree.style(item.taffy).unwrap() != &flex {
                self.tree.set_style(item.taffy, flex).unwrap();
                self.shaper.profile.count(|c| c.styles_written += 1);
                style_written = true;
            }
        }
        // set_style already invalidates this node and its ancestors.
        if !is_new && intrinsic_changed && !style_written {
            self.tree.mark_dirty(item.taffy).unwrap();
            self.shaper.profile.count(|c| c.explicit_dirty_marks += 1);
        }
        pass.layout_changed |= style_written || intrinsic_changed;
        if let Some(scale) = pass.scroll_scale {
            item.scroll *= scale;
        }
        if !pass.layout_changed && (item.eager_fit() || (needs_rebuild && positive(item.clip))) {
            item.fit_label(&mut self.shaper, self.viewport.unwrap().1);
        }
        let propagate = item.inherited_changed || stack_changed;
        if geometry_changed && !pass.layout_changed {
            let _geometry = self.profile().enter(Stage::Geometry);
            pass.geometry_changed = true;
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

fn flag(when: bool, mask: u8) -> u8 {
    if when { mask } else { 0 }
}
