use std::ops::{Index, IndexMut};

use super::{FastMap, NodeId, PaintedNode};
use crate::app::MAX_NODES;

// A traversal slot is valid only until the next removal or compaction.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Slot(u32);

impl Slot {
    pub(super) fn to_taffy(self) -> taffy::NodeId {
        taffy::NodeId::new(self.0 as u64)
    }
}

impl Index<Slot> for PaintedNodes {
    type Output = PaintedNode;

    fn index(&self, slot: Slot) -> &PaintedNode {
        &self.entries[slot.0 as usize].1
    }
}

impl IndexMut<Slot> for PaintedNodes {
    fn index_mut(&mut self, slot: Slot) -> &mut PaintedNode {
        &mut self.entries[slot.0 as usize].1
    }
}

#[derive(Default)]
pub(super) struct PaintedNodes {
    slots: FastMap<NodeId, u32>,
    entries: Vec<(NodeId, PaintedNode)>,
}

impl PaintedNodes {
    pub(super) fn len(&self) -> usize {
        self.entries.len()
    }

    #[allow(clippy::wrong_self_convention)]
    pub(super) fn from_taffy(&self, id: taffy::NodeId) -> Slot {
        let index = u64::from(id);
        assert!(index < self.len() as u64, "invalid layout slot");
        Slot(index as u32)
    }

    #[cfg(test)]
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
    ) -> Slot {
        Slot(
            *self
                .slots
                .entry(id)
                .or_insert_with(|| Self::push(&mut self.entries, id, make())),
        )
    }

    pub(super) fn remove(&mut self, id: &NodeId) -> Option<(Slot, PaintedNode)> {
        let slot = self.slots.remove(id)?;
        let (_, node) = self.entries.swap_remove(slot as usize);
        if let Some((moved, _)) = self.entries.get(slot as usize) {
            *self.slots.get_mut(moved).unwrap() = slot;
        }
        Some((Slot(slot), node))
    }

    // Undo swap_removes in LIFO order as new nodes fill the holes. Any tail
    // survivor restored to its original slot can keep its cached measurements.
    pub(super) fn fill_holes(&mut self, ids: impl Iterator<Item = NodeId>, holes: &mut Vec<Slot>) {
        for id in ids {
            let std::collections::hash_map::Entry::Vacant(entry) = self.slots.entry(id) else {
                continue;
            };
            let hole = holes.pop().unwrap();
            entry.insert(hole.0);
            let mut new = (id, PaintedNode::new());
            if let Some(displaced) = self.entries.get_mut(hole.0 as usize) {
                std::mem::swap(displaced, &mut new);
                *self.slots.get_mut(&new.0).unwrap() = self.entries.len() as u32;
            }
            self.entries.push(new);
            if holes.is_empty() {
                break;
            }
        }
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
