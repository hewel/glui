use taffy::{
    AvailableSpace, Cache, CacheTree, ClearState, DetailedGridInfo, DetailedLayoutInfo, Display,
    Layout, LayoutContainingBlock, LayoutFlexboxContainer, LayoutGridContainer, LayoutInput,
    LayoutOutput, LayoutPartialTree, NodeId, RoundTree, RunMode, Size, Style, TraversePartialTree,
    TraverseTree, compute_cached_layout, compute_flexbox_layout, compute_grid_layout,
    compute_hidden_layout, compute_leaf_layout, compute_oof_layout, compute_root_layout,
    round_layout,
};

use super::super::{Kind, PaintedNode, PaintedNodes, Painter, Scene, Shaper, Slot};
use crate::app::Stage;

pub(in crate::app::paint) struct SolverState {
    cache: Cache,
    pub(in crate::app::paint) unrounded_layout: Layout,
    pub(in crate::app::paint) final_layout: Layout,
    pub(in crate::app::paint) hoisted: Vec<Slot>,
    pub(in crate::app::paint) detailed: DetailedLayoutInfo<String>,
}

impl Default for SolverState {
    fn default() -> Self {
        Self {
            cache: Cache::default(),
            unrounded_layout: Layout::default(),
            final_layout: Layout::default(),
            hoisted: Vec::new(),
            detailed: DetailedLayoutInfo::None,
        }
    }
}

impl SolverState {
    pub(super) fn invalidate(&mut self) {
        self.cache.clear();
        self.hoisted.clear();
        self.detailed = DetailedLayoutInfo::None;
    }
}

impl PaintedNodes {
    pub(super) fn mark_dirty_slot(&mut self, mut slot: Slot, scene: &Scene, order: &[Slot]) {
        loop {
            let item = &mut self[slot];
            // A grid that switches to flex won't publish new grid data.
            item.solver.detailed = DetailedLayoutInfo::None;
            if matches!(item.solver.cache.clear(), ClearState::AlreadyEmpty) {
                break;
            }
            let Some(parent) = scene.nodes[item.index].parent else {
                break;
            };
            slot = order[parent];
        }
    }
}

impl Painter {
    pub(super) fn measure_tree(&mut self, scene: &Scene, viewport: Size<f32>, zoom: f32) {
        #[cfg(test)]
        {
            self.layout_runs += 1;
        }
        let _solver = self.profile().enter(Stage::Taffy);
        self.profile().count(|c| c.taffy_solves += 1);
        let root = self.order_slots[0].to_taffy();
        let mut tree = SolverView {
            nodes: &mut self.nodes,
            child_slots: &self.child_slots,
            scene,
            shaper: &self.shaper,
            zoom,
        };
        compute_root_layout(&mut tree, root, viewport.map(AvailableSpace::Definite));
        round_layout(&mut tree, root);
    }
}

// Solver IDs are dense slots, valid only for the lifetime of this topology.
struct SolverView<'a> {
    nodes: &'a mut PaintedNodes,
    child_slots: &'a [Slot],
    scene: &'a Scene,
    shaper: &'a Shaper,
    zoom: f32,
}

impl SolverView<'_> {
    fn node(&self, id: NodeId) -> &PaintedNode {
        &self.nodes[self.nodes.from_taffy(id)]
    }

    fn state(&mut self, id: NodeId) -> &mut SolverState {
        let slot = self.nodes.from_taffy(id);
        &mut self.nodes[slot].solver
    }

    fn children(&self, id: NodeId) -> &[Slot] {
        let node = self.node(id);
        let start = node.child_start as usize;
        &self.child_slots[start..start + node.child_len as usize]
    }

    fn leaf(&mut self, id: NodeId, inputs: LayoutInput) -> LayoutOutput {
        let slot = self.nodes.from_taffy(id);
        let item = &mut self.nodes[slot];
        let zoom = self.zoom;
        let profile = &self.shaper.profile;
        compute_leaf_layout(
            inputs,
            item.flex.as_ref(),
            |_, _| 0.0,
            |known, available| {
                if let Some(label) = &mut item.label {
                    let _measure = profile.enter(Stage::TextMeasure);
                    return label.measure(
                        known.width,
                        available.width,
                        item.wrap,
                        zoom,
                        self.scene.nodes[item.index].kind == Kind::Input,
                        profile,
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
    }
}

impl TraversePartialTree for SolverView<'_> {
    type ChildIter<'a>
        = std::iter::Map<std::iter::Copied<std::slice::Iter<'a, Slot>>, fn(Slot) -> NodeId>
    where
        Self: 'a;

    fn child_ids(&self, id: NodeId) -> Self::ChildIter<'_> {
        self.children(id).iter().copied().map(Slot::to_taffy)
    }
    fn child_count(&self, id: NodeId) -> usize {
        self.node(id).child_len as usize
    }
    fn get_child_id(&self, id: NodeId, index: usize) -> NodeId {
        self.children(id)[index].to_taffy()
    }
}

impl TraverseTree for SolverView<'_> {}

impl LayoutPartialTree for SolverView<'_> {
    type CoreContainerStyle<'a>
        = &'a Style
    where
        Self: 'a;
    type CustomIdent = String;

    fn get_core_container_style(&self, id: NodeId) -> &Style {
        &self.node(id).flex
    }
    fn set_unrounded_layout(&mut self, id: NodeId, layout: &Layout) {
        self.state(id).unrounded_layout = *layout;
    }
    fn compute_child_layout(&mut self, id: NodeId, inputs: LayoutInput) -> LayoutOutput {
        if inputs.run_mode == RunMode::PerformHiddenLayout {
            // Rounding skips out-of-flow descendants of hidden containers.
            self.state(id).final_layout = Layout::with_order(0);
            return compute_hidden_layout(self, id);
        }
        compute_cached_layout(self, id, inputs, |tree, id, inputs| {
            let item = tree.node(id);
            let mut output = match (item.flex.display, item.child_len) {
                (Display::None, _) => compute_hidden_layout(tree, id),
                (_, 0) => tree.leaf(id, inputs),
                (Display::Flex, _) => compute_flexbox_layout(tree, id, inputs),
                (Display::Grid, _) => compute_grid_layout(tree, id, inputs),
            };
            // A measurement must not overwrite hoisted geometry: the next
            // full layout may reuse its cached output without revisiting it.
            if inputs.run_mode == RunMode::PerformLayout {
                compute_oof_layout(tree, id, &mut output);
            }
            output
        })
    }
}

impl LayoutFlexboxContainer for SolverView<'_> {
    type FlexboxContainerStyle<'a>
        = &'a Style
    where
        Self: 'a;
    type FlexboxItemStyle<'a>
        = &'a Style
    where
        Self: 'a;

    fn get_flexbox_container_style(&self, id: NodeId) -> &Style {
        &self.node(id).flex
    }
    fn get_flexbox_child_style(&self, id: NodeId) -> &Style {
        &self.node(id).flex
    }
}

impl LayoutGridContainer for SolverView<'_> {
    type GridContainerStyle<'a>
        = &'a Style
    where
        Self: 'a;
    type GridItemStyle<'a>
        = &'a Style
    where
        Self: 'a;

    fn get_grid_container_style(&self, id: NodeId) -> &Style {
        &self.node(id).flex
    }
    fn get_grid_child_style(&self, id: NodeId) -> &Style {
        &self.node(id).flex
    }
    fn set_detailed_grid_info(&mut self, id: NodeId, info: DetailedGridInfo<String>) {
        self.state(id).detailed = DetailedLayoutInfo::Grid(Box::new(info));
    }
}

impl LayoutContainingBlock for SolverView<'_> {
    type OofItemStyle<'a>
        = &'a Style
    where
        Self: 'a;

    fn get_oof_item_style(&self, id: NodeId) -> &Style {
        &self.node(id).flex
    }
    fn clear_hoisted_children(&mut self, id: NodeId) {
        self.state(id).hoisted.clear();
    }
    fn add_hoisted_children(&mut self, id: NodeId, hoisted: &[NodeId]) {
        let slot = self.nodes.from_taffy(id);
        for &child in hoisted {
            let child = self.nodes.from_taffy(child);
            self.nodes[slot].solver.hoisted.push(child);
        }
    }
    fn get_detailed_layout_info(&self, id: NodeId) -> &DetailedLayoutInfo<String> {
        &self.node(id).solver.detailed
    }
}

impl CacheTree for SolverView<'_> {
    fn cache_get(&self, id: NodeId, input: &LayoutInput) -> Option<LayoutOutput> {
        self.node(id).solver.cache.get(input)
    }
    fn cache_store(&mut self, id: NodeId, input: &LayoutInput, output: LayoutOutput) {
        self.state(id).cache.store(input, output);
    }
    fn cache_clear(&mut self, id: NodeId) {
        self.state(id).invalidate();
    }
}

impl RoundTree for SolverView<'_> {
    fn get_unrounded_layout(&self, id: NodeId) -> Layout {
        self.node(id).solver.unrounded_layout
    }
    fn set_final_layout(&mut self, id: NodeId, layout: &Layout) {
        self.state(id).final_layout = *layout;
    }
    fn is_out_of_flow(&self, id: NodeId) -> bool {
        let style = &self.node(id).flex;
        style.position.is_out_of_flow() && style.display != Display::None
    }
    fn hoisted_child_count(&self, id: NodeId) -> usize {
        self.node(id).solver.hoisted.len()
    }
    fn get_hoisted_child_id(&self, id: NodeId, index: usize) -> NodeId {
        self.node(id).solver.hoisted[index].to_taffy()
    }
}
