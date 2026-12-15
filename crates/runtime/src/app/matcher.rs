use super::{FragmentShape, Kind, Node, NodeId};
use std::{
    collections::{HashMap, VecDeque},
    ops::Range,
    rc::Rc,
};

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) enum Identity {
    Root,
    Position(usize),
    Key(i64),
    StringKey(Rc<String>),
}

// Duplicate IDs match in sibling order. Unique IDs need no queue allocation.
struct NamedSiblings {
    first: usize,
    rest: VecDeque<usize>,
}

/// One index per replacement, never shared between adjacent children sites.
pub(super) struct Matcher<'a> {
    nodes: &'a [Node],
    root: Option<usize>,
    children: HashMap<(usize, Identity), usize>,
    named: HashMap<usize, HashMap<&'a str, NamedSiblings>>,
}

impl<'a> Matcher<'a> {
    pub(super) fn new(nodes: &'a [Node], mut old: Range<usize>, shape: FragmentShape) -> Self {
        let mut matcher = Self {
            nodes,
            root: if shape == FragmentShape::Node {
                old.next()
            } else {
                None
            },
            children: HashMap::new(),
            named: HashMap::new(),
        };
        matcher.index_children(old);
        matcher
    }

    // Row interiors enter the index only when the renderer changes.
    pub(super) fn index_children(&mut self, range: Range<usize>) {
        let mut i = range.start;
        // A children fragment numbers its own list locally. When an enclosing
        // branch replaces several such sites, match their flattened positions.
        let mut positions: Vec<(usize, usize)> = Vec::new();
        while i < range.end {
            let node = &self.nodes[i];
            let parent = node.parent.expect("descendant");
            let identity = if matches!(node.identity, Identity::Position(_)) {
                while positions.last().is_some_and(|&(p, _)| p > parent) {
                    positions.pop();
                }
                if positions.last().is_none_or(|&(p, _)| p != parent) {
                    positions.push((parent, 0));
                }
                let (_, position) = positions.last_mut().unwrap();
                *position += 1;
                Identity::Position(*position - 1)
            } else {
                node.identity.clone()
            };
            if matches!(identity, Identity::Position(_)) && !node.attrs.id.is_empty() {
                self.named
                    .entry(parent)
                    .or_default()
                    .entry(&node.attrs.id)
                    .and_modify(|siblings| siblings.rest.push_back(i))
                    .or_insert_with(|| NamedSiblings {
                        first: i,
                        rest: VecDeque::new(),
                    });
            } else {
                self.children.insert((parent, identity), i);
            }
            i += node.render.as_ref().map_or(1, |row| row.len);
        }
    }

    pub(super) fn unmatched(&self) -> impl Iterator<Item = usize> + '_ {
        self.children.values().copied()
    }

    // Keyed rows need the candidate before rendering to decide whether to retain it.
    pub(super) fn take_key(&mut self, parent: Option<usize>, key: &Identity) -> Option<usize> {
        self.children.remove(&(parent?, key.clone()))
    }

    /// `previous` is the matched old parent for positional children, or the
    /// already consumed candidate for a re-rendered key. Only a match can
    /// supply an old parent to the next level.
    pub(super) fn resolve(
        &mut self,
        identity: &Identity,
        previous: Option<usize>,
        kind: Kind,
        name: &str,
        next: &mut NodeId,
    ) -> (NodeId, Option<usize>) {
        let candidate = match identity {
            Identity::Root => self.root.take(),
            Identity::Position(_) if !name.is_empty() => previous.and_then(|parent| {
                let named = self.named.get_mut(&parent)?;
                let siblings = named.get_mut(name)?;
                let first = siblings.first;
                if let Some(next) = siblings.rest.pop_front() {
                    siblings.first = next;
                } else {
                    named.remove(name);
                }
                Some(first)
            }),
            Identity::Position(_) => {
                previous.and_then(|p| self.children.remove(&(p, identity.clone())))
            }
            Identity::Key(_) | Identity::StringKey(_) => previous,
        };
        // Consume before checking compatibility: never skip a duplicate of the wrong kind.
        if let Some(i) = candidate
            && self.nodes[i].kind == kind
            && self.nodes[i].attrs.id == name
        {
            (self.nodes[i].id, Some(i))
        } else {
            let id = *next;
            *next += 1;
            (id, None)
        }
    }
}
