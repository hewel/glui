use std::ops::Index;

use super::{FastMap, NodeId, PaintedNode};
use crate::app::MAX_NODES;

// A traversal slot is valid only until the next removal or compaction.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Slot(u32);

#[derive(Default)]
pub(super) struct PaintedNodes {
    slots: FastMap<NodeId, u32>,
    entries: Vec<(NodeId, PaintedNode)>,
}

impl PaintedNodes {
    pub(super) fn len(&self) -> usize {
        self.entries.len()
    }

    pub(super) fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub(super) fn capacity(&self) -> usize {
        self.entries.capacity()
    }

    pub(super) fn reserve(&mut self, additional: usize) {
        self.slots.reserve(additional);
        let required = self.len().saturating_add(additional);
        if required > self.capacity() {
            Self::grow(&mut self.entries, required);
        }
    }

    #[cold]
    fn grow(entries: &mut Vec<(NodeId, PaintedNode)>, required: usize) {
        let cap = entries.capacity();
        let target = if cap == 0 {
            required.saturating_add(required.div_ceil(16))
        } else {
            cap.saturating_add(cap.div_ceil(8))
        };
        entries.reserve_exact(target.min(MAX_NODES).max(required) - entries.len());
    }

    pub(super) fn slot(&self, id: &NodeId) -> Option<Slot> {
        self.slots.get(id).copied().map(Slot)
    }

    pub(super) fn get_slot(&self, slot: Slot, expected: NodeId) -> &PaintedNode {
        let entry = &self.entries[slot.0 as usize];
        debug_assert_eq!(entry.0, expected);
        &entry.1
    }

    pub(super) fn get_slot_mut(&mut self, slot: Slot, expected: NodeId) -> &mut PaintedNode {
        let entry = &mut self.entries[slot.0 as usize];
        debug_assert_eq!(entry.0, expected);
        &mut entry.1
    }

    pub(super) fn get(&self, id: &NodeId) -> Option<&PaintedNode> {
        Some(self.get_slot(self.slot(id)?, *id))
    }

    pub(super) fn get_mut(&mut self, id: &NodeId) -> Option<&mut PaintedNode> {
        Some(self.get_slot_mut(self.slot(id)?, *id))
    }

    pub(super) fn contains_key(&self, id: &NodeId) -> bool {
        self.slots.contains_key(id)
    }

    fn push(entries: &mut Vec<(NodeId, PaintedNode)>, id: NodeId, node: PaintedNode) -> u32 {
        let slot = u32::try_from(entries.len()).expect("painted node slot overflow");
        if entries.len() == entries.capacity() {
            Self::grow(entries, entries.len() + 1);
        }
        entries.push((id, node));
        slot
    }

    #[cfg(test)]
    pub(super) fn insert(&mut self, id: NodeId, node: PaintedNode) -> Option<PaintedNode> {
        use std::collections::hash_map::Entry;
        match self.slots.entry(id) {
            Entry::Occupied(entry) => Some(std::mem::replace(
                &mut self.entries[*entry.get() as usize].1,
                node,
            )),
            Entry::Vacant(entry) => {
                entry.insert(Self::push(&mut self.entries, id, node));
                None
            }
        }
    }

    pub(super) fn get_or_insert_with(
        &mut self,
        id: NodeId,
        make: impl FnOnce() -> PaintedNode,
    ) -> &mut PaintedNode {
        let slot = self
            .slots
            .entry(id)
            .or_insert_with(|| Self::push(&mut self.entries, id, make()));
        &mut self.entries[*slot as usize].1
    }

    pub(super) fn remove(&mut self, id: &NodeId) -> Option<PaintedNode> {
        let slot = self.slots.remove(id)?;
        let (_, node) = self.entries.swap_remove(slot as usize);
        if let Some((moved, _)) = self.entries.get(slot as usize) {
            *self.slots.get_mut(moved).unwrap() = slot;
        }
        Some(node)
    }

    pub(super) fn retain_compact(
        &mut self,
        mut keep: impl FnMut(&NodeId, &mut PaintedNode) -> bool,
    ) {
        self.entries.retain_mut(|(id, node)| keep(id, node));
        self.slots.clear();
        // Every surviving index fits because push checked the original length.
        for (index, (id, _)) in self.entries.iter().enumerate() {
            self.slots.insert(*id, index as u32);
        }
    }

    pub(super) fn iter(&self) -> impl Iterator<Item = (&NodeId, &PaintedNode)> {
        self.entries.iter().map(|(id, node)| (id, node))
    }

    pub(super) fn iter_mut(&mut self) -> impl Iterator<Item = (&NodeId, &mut PaintedNode)> {
        self.entries.iter_mut().map(|(id, node)| (&*id, node))
    }

    pub(super) fn keys(&self) -> impl Iterator<Item = &NodeId> {
        self.iter().map(|(id, _)| id)
    }

    pub(super) fn values(&self) -> impl Iterator<Item = &PaintedNode> {
        self.iter().map(|(_, node)| node)
    }

    pub(super) fn values_mut(&mut self) -> impl Iterator<Item = &mut PaintedNode> {
        self.iter_mut().map(|(_, node)| node)
    }

    #[cfg(any(debug_assertions, test))]
    pub(super) fn assert_consistent(&self) {
        assert_eq!(self.slots.len(), self.entries.len());
        for (index, id) in self.keys().enumerate() {
            assert_eq!(self.slots[id] as usize, index);
        }
    }

    #[cfg(test)]
    pub(super) fn index_capacity(&self) -> usize {
        self.slots.capacity()
    }
}

impl Index<&NodeId> for PaintedNodes {
    type Output = PaintedNode;

    fn index(&self, id: &NodeId) -> &Self::Output {
        &self.entries[self.slots[id] as usize].1
    }
}
