use std::collections::{BTreeSet, HashMap};

use anyhow::{Result, anyhow, ensure};
use blitz_dom::{BaseDocument, Namespace, Node, NodeId, QualName, ns};

use crate::protocol::{Id, MAX_OPS, Op};

const ROOT: Id = 0;
const MAX_NODES: usize = 65_536; // Includes the root and any in-flight detached nodes.
const MAX_DEPTH: usize = 128; // Edges from the root of any component.

pub(crate) struct Nodes {
    logical_to_native: HashMap<Id, NodeId>,
    native_to_logical: HashMap<NodeId, Id>,
    issued: Id,
}

impl Nodes {
    pub(crate) fn new(body: NodeId) -> Self {
        Self {
            logical_to_native: HashMap::from([(ROOT, body)]),
            native_to_logical: HashMap::from([(body, ROOT)]),
            issued: ROOT,
        }
    }

    pub(crate) fn logical(&self, node: NodeId) -> Option<Id> {
        self.native_to_logical.get(&node).copied()
    }

    pub(crate) fn native(&self, id: Id) -> Option<NodeId> {
        self.logical_to_native.get(&id).copied()
    }

    pub(crate) fn len(&self) -> usize {
        self.logical_to_native.len()
    }

    pub(crate) fn preflight(&self, document: &BaseDocument, ops: &[Op<'_>]) -> Result<usize> {
        ensure!(
            ops.len() <= MAX_OPS,
            "operation {MAX_OPS}: batch operation limit exceeded"
        );
        let mut tree = Preflight {
            nodes: self,
            document,
            edits: HashMap::new(),
            added_links: BTreeSet::new(),
            removed: Vec::new(),
            issued: self.issued,
            live: self.len(),
        };
        for (index, op) in ops.iter().enumerate() {
            tree.apply(op, index)
                .map_err(|kind| anyhow!("operation {index}: {kind}"))?;
        }
        if let Some(index) = tree
            .edits
            .values()
            .flatten()
            .filter(|node| node.parent.is_none())
            .filter_map(|node| node.created_at)
            .min()
        {
            return Err(anyhow!("operation {index}: detached node at batch end"));
        }
        Ok(tree.live)
    }

    /// Replay only after `preflight` succeeds for these operations and this unmodified document.
    pub(crate) fn replay(&mut self, document: &mut BaseDocument, ops: &[Op<'_>]) -> Result<()> {
        if ops.is_empty() {
            return Ok(());
        }
        let mut document = document.mutate();
        for (index, op) in ops.iter().enumerate() {
            let resolve = |id| {
                self.native(id)
                    .filter(|&node| document.doc.get_node(node).is_some())
                    .ok_or_else(|| anyhow!("operation {index}: missing native node during replay"))
            };
            match op {
                Op::Element(id, tag) => {
                    let node = document.create_element(
                        QualName::new(None, ns!(html), tag.as_ref().into()),
                        Vec::new(),
                    );
                    self.record(*id, node);
                }
                Op::Text(id, text) => {
                    let node = document.create_text_node(text);
                    self.record(*id, node);
                }
                Op::SetText(id, text) => {
                    let node = resolve(*id)?;
                    document.set_node_text(node, text);
                }
                Op::Attr(id, name, value) => {
                    let node = resolve(*id)?;
                    let name = QualName::new(None, Namespace::default(), name.as_ref().into());
                    match value {
                        Some(value) => document.set_attribute(node, name, value),
                        None => document.clear_attribute(node, name),
                    }
                }
                Op::Insert(parent, id, before) => {
                    let node = resolve(*id)?;
                    let parent = resolve(*parent)?;
                    if let Some(before) = before {
                        let anchor = resolve(*before)?;
                        if anchor == node {
                            continue;
                        }
                        document.insert_nodes_before(anchor, &[node]);
                    } else {
                        document.append_children(parent, &[node]);
                    }
                }
                Op::Remove(id) => {
                    let node = resolve(*id)?;
                    // beta.7's deferred stylesheet/form jobs index their target slots.
                    // Drain before freeing any of those slots; keep the same mutator.
                    document.flush();
                    document.remove_and_drop_node_with(node, &mut |dropped| {
                        if let Some(id) = self.native_to_logical.remove(&dropped) {
                            self.logical_to_native.remove(&id);
                        }
                    });
                }
            }
        }
        Ok(())
    }

    fn record(&mut self, id: Id, node: NodeId) {
        self.logical_to_native.insert(id, node);
        self.native_to_logical.insert(node, id);
        // A single high-water mark retires IDs even after their native slots are recycled.
        self.issued = id;
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Element,
    Text,
}

#[derive(Clone, Copy)]
struct State {
    kind: Kind,
    parent: Option<Id>,
    created_at: Option<usize>,
}

type Validation<T> = std::result::Result<T, &'static str>;

struct Preflight<'a> {
    nodes: &'a Nodes,
    document: &'a BaseDocument,
    // Missing entry: read the DOM. `None`: deleted during this batch.
    edits: HashMap<Id, Option<State>>,
    // Only links that aren't in the underlying DOM; order isn't needed to validate anchors.
    added_links: BTreeSet<(Id, Id)>,
    removed: Vec<Id>,
    issued: Id,
    live: usize,
}

impl Preflight<'_> {
    fn apply(&mut self, op: &Op<'_>, index: usize) -> Validation<()> {
        match op {
            Op::Element(id, tag) => {
                // The body-only bridge does not own document metadata. In particular beta.7
                // retains pending title updates even after flush(), so it cannot safely drop one.
                if ["html", "head", "body", "title"]
                    .iter()
                    .any(|name| tag.eq_ignore_ascii_case(name))
                {
                    return Err("document-level element is not supported");
                }
                self.create(*id, Kind::Element, index)
            }
            Op::Text(id, _) => self.create(*id, Kind::Text, index),
            Op::SetText(id, _) => {
                unrooted(*id)?;
                if self.node(*id)?.kind != Kind::Text {
                    return Err("text update requires a text node");
                }
                Ok(())
            }
            Op::Attr(id, _, _) => {
                unrooted(*id)?;
                if self.node(*id)?.kind != Kind::Element {
                    return Err("attribute update requires an element");
                }
                Ok(())
            }
            Op::Insert(parent, id, before) => self.insert(*parent, *id, *before),
            Op::Remove(id) => self.remove(*id),
        }
    }

    fn create(&mut self, id: Id, kind: Kind, index: usize) -> Validation<()> {
        unrooted(id)?;
        if id <= self.issued {
            return if self.node(id).is_ok() {
                Err("duplicate logical ID")
            } else {
                Err("non-monotonic logical ID")
            };
        }
        if self.live == MAX_NODES {
            return Err("live node limit exceeded");
        }
        self.issued = id;
        self.live += 1;
        self.edits.insert(
            id,
            Some(State {
                kind,
                parent: None,
                created_at: Some(index),
            }),
        );
        Ok(())
    }

    fn insert(&mut self, parent: Id, id: Id, before: Option<Id>) -> Validation<()> {
        unrooted(id)?;
        let mut node = self.node(id)?;
        if self.node(parent)?.kind != Kind::Element {
            return Err("insert parent requires an element");
        }
        if let Some(anchor) = before
            && self.node(anchor)?.parent != Some(parent)
        {
            return Err("anchor is not a child of insert parent");
        }
        if node.parent == Some(parent) {
            return Ok(());
        }
        let depth = self.depth(parent, Some(id))? + 1;
        if depth > MAX_DEPTH
            || (node.kind == Kind::Element
                && depth > self.depth(id, None)?
                && !self.subtree_fits(id, MAX_DEPTH - depth))
        {
            return Err("tree depth limit exceeded");
        }

        if let Some(old_parent) = node.parent {
            self.added_links.remove(&(old_parent, id));
        }
        if self.original_parent(id) != Some(parent) {
            self.added_links.insert((parent, id));
        }
        node.parent = Some(parent);
        self.edits.insert(id, Some(node));
        Ok(())
    }

    fn remove(&mut self, id: Id) -> Validation<()> {
        unrooted(id)?;
        self.node(id)?;
        let mut removed = std::mem::take(&mut self.removed);
        removed.push(id);
        // Gather before tombstoning, since projected child lists filter removed links.
        let mut cursor = 0;
        while let Some(&id) = removed.get(cursor) {
            removed.extend(self.children(id));
            cursor += 1;
        }
        self.live -= removed.len();
        for id in removed.drain(..) {
            if let Some(parent) = self.node(id)?.parent {
                self.added_links.remove(&(parent, id));
            }
            self.edits.insert(id, None);
        }
        self.removed = removed;
        Ok(())
    }

    fn node(&self, id: Id) -> Validation<State> {
        if let Some(edit) = self.edits.get(&id) {
            return edit.ok_or("stale node reference");
        }
        let node = self.original_node(id).ok_or(if id <= self.issued {
            "stale node reference"
        } else {
            "unknown node reference"
        })?;
        let kind = if node.element_data().is_some() {
            Kind::Element
        } else if node.text_data().is_some() {
            Kind::Text
        } else {
            return Err("unsupported native node kind");
        };
        Ok(State {
            kind,
            parent: node.parent.and_then(|parent| self.nodes.logical(parent)),
            created_at: None,
        })
    }

    fn original_node(&self, id: Id) -> Option<&Node> {
        self.document.get_node(self.nodes.native(id)?)
    }

    fn original_parent(&self, id: Id) -> Option<Id> {
        self.nodes.logical(self.original_node(id)?.parent?)
    }

    fn children(&self, id: Id) -> impl Iterator<Item = Id> + '_ {
        self.original_node(id)
            .into_iter()
            .flat_map(|node| node.children.iter())
            .filter_map(|&child| self.nodes.logical(child))
            .filter(move |child| {
                self.edits
                    .get(child)
                    .is_none_or(|edit| edit.is_some_and(|node| node.parent == Some(id)))
            })
            .chain(
                self.added_links
                    .range((id, Id::MIN)..=(id, Id::MAX))
                    .map(|&(_, child)| child),
            )
    }

    fn depth(&self, mut id: Id, excluded: Option<Id>) -> Validation<usize> {
        let mut depth = 0;
        loop {
            if Some(id) == excluded {
                return Err("insert would create a cycle");
            }
            let Some(parent) = self.node(id)?.parent else {
                return Ok(depth);
            };
            id = parent;
            depth += 1;
        }
    }

    fn subtree_fits(&self, id: Id, remaining: usize) -> bool {
        self.children(id)
            .all(|child| remaining > 0 && self.subtree_fits(child, remaining - 1))
    }
}

fn unrooted(id: Id) -> Validation<()> {
    if id == ROOT {
        Err("immutable logical root")
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests;
