use std::{collections::HashSet, ops::Range};

use anyhow::{Context, Result, bail, ensure};
use glui_bytecode::{
    FragmentShape, Kind,
    abi::{UI_DEPTH_LIMIT, ViewTag},
};
use glui_vm::{Value, Vm};

use super::{
    CompiledScope, Identity, Node, NodeId, Observer, Scene, SiteRef,
    budget::{Budget, retained_bytes},
    compose,
    matcher::Matcher,
    paint::Painter,
};

// Keyed rows are contiguous in preorder. The whole range is immutable until
// its renderer changes, including any nested keyed lists.
pub struct Row {
    source: RowSource,
    pub len: usize,
    bytes: usize,
}

enum RowSource {
    Deferred(Value),
    Compiled { template: u32, item: Value },
}

impl RowSource {
    fn same(&self, other: &Self, vm: &mut Vm) -> bool {
        let (a, b) = match (self, other) {
            (Self::Deferred(a), Self::Deferred(b)) => (a, b),
            (
                Self::Compiled {
                    template: x,
                    item: a,
                },
                Self::Compiled {
                    template: y,
                    item: b,
                },
            ) if x == y => (a, b),
            _ => return false,
        };
        vm.same_bounded(a, b, super::REUSE_WORK) == Some(true)
    }
}

pub enum Activation<'a> {
    Scope(usize),
    Keyed(SiteRef, &'a Value),
}

#[cfg(any(test, feature = "test-support"))]
impl Row {
    pub fn assert_range(&self, nodes: &[Node]) {
        assert_eq!(self.len, nodes.len());
        let bytes = nodes
            .iter()
            .map(|node| {
                retained_bytes(node)
                    + match &node.identity {
                        Identity::StringKey(key) => key.len(),
                        _ => 0,
                    }
            })
            .sum::<usize>();
        assert_eq!(self.bytes, bytes);
    }
}

pub fn retained_size(mut nodes: &[Node]) -> usize {
    let mut bytes = 0;
    while let Some(node) = nodes.first() {
        if let Some(row) = &node.render {
            bytes += row.bytes;
            nodes = &nodes[row.len..];
        } else {
            bytes += retained_bytes(node);
            nodes = &nodes[1..];
        }
    }
    bytes
}

struct Retain {
    at: usize,
    old: Range<usize>,
    parent: usize,
}

impl Retain {
    fn rebase(&self, nodes: &mut [Node], base: usize) {
        let start = base + self.at;
        nodes[start].parent = Some(self.parent);
        if start != self.old.start {
            for node in &mut nodes[start + 1..start + self.old.len()] {
                let parent = node.parent.as_mut().expect("descendant");
                *parent = start + (*parent - self.old.start);
            }
        }
    }
}

const _: () = assert!(super::MAX_NODES < u16::MAX as usize);

// Map each source slot to its final position. Only the excess of a growing
// fragment needs new slots; obsolete nodes supply all other gaps.
fn permute(
    nodes: &mut Vec<Node>,
    range: Range<usize>,
    m: usize,
    retained: &[Retain],
    placed: Vec<Node>,
    painter: &Painter,
) {
    let base = range.start;
    let n = range.len();
    let k = n.max(m);
    let mut to = vec![u16::MAX; k];
    painter.profile().count(|c| {
        c.commit_scratch_bytes += (to.capacity() * size_of::<u16>()) as u64;
    });

    let mut end = 0;
    let mut count = 0;
    for row in retained {
        assert!(!row.old.is_empty() && base <= row.old.start && row.old.end <= range.end);
        let len = row.old.len();
        assert!(end <= row.at && row.at <= m && len <= m - row.at);
        end = row.at + len;
        count += len;
        let src = row.old.start - base;
        for (slot, dst) in to[src..src + len].iter_mut().zip(row.at..end) {
            assert_eq!(*slot, u16::MAX, "key used once");
            *slot = dst as u16;
        }
    }
    assert_eq!(count + placed.len(), m);

    // The gaps complement the disjoint retained destinations. Append the
    // discard suffix so every unassigned source has exactly one destination.
    let mut cursor = 0;
    let mut gaps = retained
        .iter()
        .flat_map(|row| {
            let gap = cursor..row.at;
            cursor = row.at + row.old.len();
            gap
        })
        .chain(end..m)
        .chain(m..n);
    let mut placed = placed.into_iter();
    for (src, slot) in to.iter_mut().enumerate() {
        if *slot != u16::MAX {
            continue;
        }
        let dst = gaps.next().expect("unassigned destination");
        if src < n && dst < m {
            nodes[base + src] = placed.next().expect("placed gap");
        }
        *slot = dst as u16;
    }
    assert!(gaps.next().is_none());
    assert_eq!(placed.len(), m.saturating_sub(n));
    if m > n {
        nodes.splice(range.end..range.end, placed);
    }

    let slice = &mut nodes[base..base + k];
    for i in 0..k {
        while usize::from(to[i]) != i {
            let j = usize::from(to[i]);
            debug_assert_ne!(usize::from(to[j]), j, "duplicate destination");
            slice.swap(i, j);
            to.swap(i, j);
        }
    }
    if n > m {
        nodes.drain(base + m..base + n);
    }
}

// Keep ranges separate so retaining a row doesn't reserve space for a Node.
#[derive(Default)]
pub struct Fragment {
    pub placed: Vec<Node>,
    retained: Vec<Retain>,
    moved: bool,
    pub len: usize,
}

struct Reconciler<'a> {
    vm: &'a mut Vm,
    next_id: &'a mut NodeId,
    budget: &'a mut Budget,
    nodes: &'a [Node],
    start: usize,
    matcher: Matcher<'a>,
    plan: Fragment,
}

impl Fragment {
    pub(super) fn retained_nodes<'a>(&'a self, scene: &'a Scene) -> impl Iterator<Item = &'a Node> {
        self.retained
            .iter()
            .flat_map(|r| &scene.nodes[r.old.clone()])
    }
    pub(super) fn activate(
        vm: &mut Vm,
        next_id: &mut NodeId,
        nodes: &[Node],
        old: Range<usize>,
        parent: Option<usize>,
        shape: FragmentShape,
        budget: &mut Budget,
        bindings: &mut compose::Bindings<'_>,
        activation: Activation<'_>,
        observer: &mut impl Observer,
    ) -> Result<Self> {
        let depth = std::iter::successors(parent, |&i| nodes[i].parent).count();
        let mut builder = Reconciler {
            vm,
            next_id,
            budget,
            nodes,
            start: old.start,
            matcher: Matcher::new(nodes, old, shape),
            plan: Fragment::default(),
        };
        let mut root = Children {
            parent,
            previous: if shape == FragmentShape::Children {
                parent
            } else {
                None
            },
            depth,
            position: (shape == FragmentShape::Children).then_some(0),
            key: None,
        };
        match activation {
            Activation::Scope(sub) => builder.scope(bindings, sub, &mut root, observer)?,
            Activation::Keyed(site, value) => {
                builder.compiled_list(bindings, site, value, &mut root, observer)?
            }
        }
        builder.finish(shape)
    }

    pub(super) fn plan(
        vm: &mut Vm,
        next_id: &mut NodeId,
        nodes: &[Node],
        old: Range<usize>,
        parent: Option<usize>,
        shape: FragmentShape,
        value: &Value,
        budget: &mut Budget,
        outer: Option<(&compose::Bindings<'_>, SiteRef)>,
    ) -> Result<Self> {
        let mut builder = Reconciler {
            vm,
            next_id,
            budget,
            nodes,
            start: old.start,
            matcher: Matcher::new(nodes, old, shape),
            plan: Fragment::default(),
        };
        let depth = std::iter::successors(parent, |&i| nodes[i].parent).count();
        match shape {
            FragmentShape::Node => {
                builder.visit(value, Identity::Root, parent, None, depth, outer)?;
            }
            FragmentShape::Children => {
                // Each site's index is private, so positions are local to this list.
                let index = parent.expect("verified children site");
                builder.visit_children(value.list()?.iter(), index, parent, depth)?;
            }
        }
        builder.finish(shape)
    }

    pub fn mount(self, nodes: &mut Vec<Node>) {
        debug_assert!(self.retained.is_empty());
        if nodes.is_empty() {
            *nodes = self.placed;
        } else {
            nodes.extend(self.placed);
        }
    }

    pub fn changed(&self, site: SiteRef, scene: &Scene, vm: &mut Vm) -> bool {
        use super::trace::binding_changed;

        self.moved
            || self.len != scene.own_range(site).len()
            || self.placed.iter().any(|node| {
                let old = &scene.nodes[scene.index[&node.id]];
                old.parent != node.parent
                || old.text != node.text
                || old.placeholder != node.placeholder
                || old.style != node.style
                || old.attrs != node.attrs
                || binding_changed(
                    vm,
                    old.attrs.lifecycle().and_then(|l| l.on_complete.as_ref()),
                    node.attrs.lifecycle().and_then(|l| l.on_complete.as_ref()),
                )
                || binding_changed(vm, old.click.as_ref(), node.click.as_ref())
                || binding_changed(vm, old.input.as_ref(), node.input.as_ref())
                // Handler equality deliberately ignores callbacks for paint.
                || old.attrs.handlers.iter().zip(&node.attrs.handlers).any(|(a, b)| {
                    binding_changed(vm, Some(&a.callback), Some(&b.callback))
                })
            })
    }

    // Retained ranges are ordered by destination. Compare only the gaps,
    // including any trailing shell, while the old scene is still intact.
    fn reordered_inside_shell(&self, old: &[Node], start: usize) -> bool {
        let mut placed = self.placed.iter();
        let mut at = 0;
        let mut moved = false;
        for row in &self.retained {
            for node in &old[at..row.at] {
                if placed.next().unwrap().id != node.id {
                    return false;
                }
            }
            moved |= row.old.start != start + row.at;
            at = row.at + row.old.len();
        }
        moved && placed.map(|n| n.id).eq(old[at..].iter().map(|n| n.id))
    }

    pub fn commit(
        self,
        site: SiteRef,
        layout: &[CompiledScope],
        scene: &mut Scene,
        painter: &mut Painter,
    ) -> bool {
        let range = scene.structural_span(layout, site);
        let structural = self.moved || self.len != range.len();
        painter.profile().count(|c| {
            c.max_old_len = c.max_old_len.max(range.len() as u64);
            c.max_new_len = c.max_new_len.max(self.len as u64);
            c.max_retained_ranges = c.max_retained_ranges.max(self.retained.len() as u64);
            c.placed_nodes += self.placed.len() as u64;
            c.retained_nodes += (self.len - self.placed.len()) as u64;
            if !structural {
                c.in_place += 1;
            }
        });
        let mut interaction_changed = false;
        // Commits run right-to-left, so the old ID index is still valid here.
        for node in &self.placed {
            if let Some(old) = scene.node(node.id) {
                interaction_changed |= old.attrs.layer_changed(&node.attrs)
                    || old.attrs.id != node.attrs.id
                    || old.attrs.disabled != node.attrs.disabled
                    || old.attrs.anchor.is_some() != node.attrs.anchor.is_some();
                let content_changed = old.text != node.text
                    || old.keyed_container != node.keyed_container
                    || old.placeholder != node.placeholder
                    || old.attrs.content_changed(&node.attrs);
                if content_changed || old.attrs != node.attrs || old.style != node.style {
                    painter.mark_changed(node.id, content_changed);
                }
            }
        }
        if !structural {
            for node in self.placed {
                let index = scene.index[&node.id];
                scene.nodes[index] = node;
            }
            return interaction_changed;
        }

        // A prefix edit (e.g. toolbar insertion or filtering the first
        // rows) can slide a contiguous retained tail with one Vec splice.
        let mut old_end = range.end;
        let mut new_end = self.len;
        let retained_tail = self.retained.iter().rev().all(|row| {
            if row.old.end != old_end || row.at + row.old.len() != new_end {
                return false;
            }
            old_end = row.old.start;
            new_end = row.at;
            true
        });
        painter.profile().count(|c| {
            if self.retained.is_empty() {
                c.full_replace += 1;
            } else if retained_tail {
                c.retained_tail += 1;
            } else if self.len == range.len() && self.placed.is_empty() {
                c.pure_reorder += 1;
            } else {
                c.mixed_structural += 1;
                if self.len == range.len()
                    && self.reordered_inside_shell(&scene.nodes[range.clone()], range.start)
                {
                    c.reorder_with_placed_shell += 1;
                }
            }
        });
        if retained_tail {
            scene.nodes.splice(range.start..old_end, self.placed);
        } else {
            permute(
                &mut scene.nodes,
                range.clone(),
                self.len,
                &self.retained,
                self.placed,
                painter,
            );
        }
        for row in &self.retained {
            row.rebase(&mut scene.nodes, range.start);
        }
        if self.len != range.len() {
            scene.shift_after(layout, site, range.len(), self.len);
            for node in &mut scene.nodes[range.start + self.len..] {
                if let Some(p) = &mut node.parent
                    && *p >= range.end
                {
                    *p = *p - range.len() + self.len;
                }
            }
        }
        true
    }
}

#[test]
fn commits_keep_subtrees_and_suffix_parents_intact() {
    use super::{FrameProfile, ScopeState, input::editor_package, paint::fixtures::node};

    let layout = CompiledScope::compile(&editor_package().template);
    let mut painter = Painter::default();
    let profile = FrameProfile::enabled();
    painter.set_profile(profile.clone());

    // Each row is a chain, so every descendant has a distinct parent.
    let check = |lengths: &[usize], order: &[usize], painter: &mut Painter| {
        let mut nodes = vec![node(0, Kind::Column, None, &[])];
        let mut ranges = Vec::new();
        for (key, &len) in lengths.iter().enumerate() {
            let start = nodes.len();
            for j in 0..len {
                let parent = if j == 0 { 0 } else { nodes.len() - 1 };
                nodes.push(node(
                    (key * 10 + j + 1) as u64,
                    Kind::Row,
                    Some(parent),
                    &[],
                ));
            }
            ranges.push(start..nodes.len());
        }
        let end = nodes.len();
        nodes.push(node(200, Kind::Row, Some(0), &[]));
        nodes.push(node(201, Kind::Text, Some(end), &[]));
        let mut scene = Scene {
            nodes,
            scopes: vec![Some(ScopeState {
                offsets: vec![1, end],
                ..Default::default()
            })],
            ..Default::default()
        };
        scene.reindex();
        let mut plan = Fragment::default();
        let mut expected = Vec::new();
        for &key in order {
            if let Some(old) = ranges.get(key) {
                plan.moved |= old.start != 1 + plan.len;
                plan.retained.push(Retain {
                    at: plan.len,
                    old: old.clone(),
                    parent: 0,
                });
            } else {
                plan.placed
                    .push(node((key * 10 + 1) as u64, Kind::Text, Some(0), &[]));
            }
            for j in 0..lengths.get(key).copied().unwrap_or(1) {
                let parent = if j == 0 { 0 } else { plan.len };
                expected.push(((key * 10 + j + 1) as u64, Some(parent)));
                plan.len += 1;
            }
        }
        let k = (end - 1).max(plan.len);
        let site = SiteRef::root(0);
        plan.commit(site, &layout, &mut scene, painter);
        let c = profile.take();
        assert_eq!(
            c.commit_scratch_bytes,
            (c.pure_reorder + c.mixed_structural) * (k * size_of::<u16>()) as u64
        );
        let suffix = 1 + expected.len();
        assert_eq!(scene.structural_span(&layout, site), 1..suffix);
        expected.extend([(200, Some(0)), (201, Some(suffix))]);
        assert_eq!(
            scene.nodes[1..]
                .iter()
                .map(|n| (n.id, n.parent))
                .collect::<Vec<_>>(),
            expected
        );
        c
    };

    assert_eq!(check(&[], &[], &mut painter).in_place, 1);
    assert_eq!(check(&[], &[0, 1], &mut painter).full_replace, 1);
    assert_eq!(check(&[1, 1], &[], &mut painter).full_replace, 1);
    for lengths in [[10; 4], [1, 3, 10, 2]] {
        assert_eq!(check(&lengths, &[0, 1, 2, 3], &mut painter).in_place, 1);
        for order in [[3, 2, 1, 0], [1, 2, 3, 0], [1, 0, 3, 2]] {
            assert_eq!(check(&lengths, &order, &mut painter).pure_reorder, 1);
        }
    }
    // Keep both ends and one interior row. Replace the other four slots
    // with two, four, or six new nodes spread across the two gaps.
    for order in [
        &[0, 5, 2, 6, 4][..],
        &[0, 5, 6, 7, 2, 8, 4],
        &[0, 5, 6, 7, 2, 8, 9, 10, 4],
    ] {
        assert_eq!(
            check(&[1, 1, 3, 3, 1], order, &mut painter).mixed_structural,
            1
        );
    }
}

fn decode_key(value: &Value) -> Result<(Identity, usize)> {
    match value {
        Value::Text(text) => Ok((Identity::StringKey(text.clone()), text.len())),
        Value::Int(n) => Ok((Identity::Key(*n), 0)),
        _ => bail!("expected a string or integer sibling key"),
    }
}

struct KeyedRows {
    parent: usize,
    previous: Option<usize>,
    keys: HashSet<Identity>,
}

struct Candidate {
    parent: usize,
    key: Identity,
    key_bytes: usize,
    before: Option<usize>,
}

impl KeyedRows {
    fn new(parent: usize, previous: Option<usize>) -> Self {
        Self {
            parent,
            previous,
            keys: HashSet::new(),
        }
    }

    // Consume only the current key: an earlier renderer can trap before
    // a later sibling's duplicate key is observable.
    fn take(&mut self, matcher: &mut Matcher<'_>, value: &Value) -> Result<Candidate> {
        let (key, key_bytes) = decode_key(value)?;
        ensure!(
            self.keys.insert(key.clone()),
            "duplicate sibling key {key:?}"
        );
        let before = matcher.take_key(self.previous, &key);
        Ok(Candidate {
            parent: self.parent,
            key,
            key_bytes,
            before,
        })
    }
}

pub struct Children {
    key: Option<Identity>,
    parent: Option<usize>,
    previous: Option<usize>,
    depth: usize,
    position: Option<usize>,
}

impl Children {
    fn identity(&mut self) -> Identity {
        let Some(position) = &mut self.position else {
            return self.key.take().unwrap_or(Identity::Root);
        };
        let identity = Identity::Position(*position);
        *position += 1;
        identity
    }
}

impl Reconciler<'_> {
    fn finish(mut self, shape: FragmentShape) -> Result<Fragment> {
        // Replacement roots match in isolation but keep their enclosing identity.
        if shape == FragmentShape::Node
            && let Some(root) = self.plan.placed.first_mut()
            && let Some(old) = self.nodes.get(self.start)
        {
            root.identity = old.identity.clone();
        }
        self.budget.profile.count(|counts| {
            for i in self.matcher.unmatched() {
                if let Some(row) = &self.nodes[i].render {
                    counts.rows_removed += self.nodes[i..i + row.len]
                        .iter()
                        .filter(|node| node.render.is_some())
                        .count() as u64;
                }
            }
        });
        Ok(self.plan)
    }

    fn scope(
        &mut self,
        bindings: &mut compose::Bindings<'_>,
        sub: usize,
        root: &mut Children,
        observer: &mut impl Observer,
    ) -> Result<()> {
        use glui_bytecode::Content;
        let sites = &bindings.template.subs[sub].sites;
        let local = bindings.deps.rows.local(sub);
        let mut offsets = if local {
            Vec::new()
        } else {
            Vec::with_capacity(sites.len() + 1)
        };
        let mut stack = bindings
            .deps
            .staged
            .scratch
            .stacks
            .pop()
            .unwrap_or_default();
        for (i, spec) in sites.iter().enumerate() {
            let index = self.start + self.plan.len;
            if !local {
                offsets.push(index);
            }
            let siblings = if let Some(parent) = spec.parent {
                while stack.last().unwrap().0 != parent {
                    stack.pop();
                }
                &mut stack.last_mut().unwrap().1
            } else {
                &mut *root
            };
            let site = SiteRef { sub, site: i };
            match &spec.content {
                Content::Branch { selector, arms, .. } => {
                    let staged = &bindings.deps.staged;
                    let arm = if local {
                        let Some(Value::Variant(result)) = &staged.bindings[*selector] else {
                            unreachable!()
                        };
                        arms[usize::from(result.tag)]
                    } else {
                        staged.scopes[sub].as_ref().unwrap().selected[&i]
                    };
                    self.scope(bindings, arm, siblings, observer)?;
                }
                Content::Element { kind, .. } => {
                    let previous = self.element(bindings, site, siblings)?;
                    if matches!(kind, Kind::Column | Kind::Row) {
                        let depth = siblings.depth + 1;
                        stack.push((
                            i,
                            Children {
                                parent: Some(index),
                                previous,
                                depth,
                                position: Some(0),
                                key: None,
                            },
                        ));
                    }
                }
                Content::Fragment { slot, shape } => {
                    let value = bindings.deps.staged.bindings[*slot]
                        .take()
                        .context("missing fragment binding")?;
                    match shape {
                        FragmentShape::Node => self.visit(
                            &value,
                            siblings.identity(),
                            siblings.parent,
                            siblings.previous,
                            siblings.depth,
                            Some((bindings, site)),
                        )?,
                        FragmentShape::Children => {
                            for item in value.list()?.iter() {
                                self.visit(
                                    item,
                                    siblings.identity(),
                                    siblings.parent,
                                    siblings.previous,
                                    siblings.depth,
                                    None,
                                )?;
                            }
                        }
                    }
                }
                Content::Keyed { list, .. } => {
                    let value = bindings.deps.staged.bindings[*list]
                        .take()
                        .context("missing keyed list")?;
                    self.compiled_list(bindings, site, &value, siblings, observer)?;
                    if !local {
                        bindings.deps.staged.keyed_lists.insert(site, value);
                    }
                }
            }
            if local {
                continue;
            }
            // A branch's continuation has been consumed by its selected root.
            // Move only modifier values into the persistent cache, never bodies.
            let mut cache = Vec::new();
            for slot in spec.modifiers.iter().filter_map(compose::dynamic_slot) {
                cache.push(
                    bindings.deps.staged.bindings[slot]
                        .take()
                        .context("missing modifier")?,
                );
            }
            if !cache.is_empty() {
                bindings.deps.staged.modifiers.insert(site, cache);
            }
        }
        if !local {
            offsets.push(self.start + self.plan.len);
            bindings.deps.staged.scopes[sub].as_mut().unwrap().offsets = offsets;
        }
        if stack.capacity() != 0 && !bindings.deps.rows.templates.is_empty() {
            stack.clear();
            bindings.deps.staged.scratch.stacks.push(stack);
        }
        Ok(())
    }

    fn element(
        &mut self,
        bindings: &mut compose::Bindings<'_>,
        site: SiteRef,
        siblings: &mut Children,
    ) -> Result<Option<usize>> {
        ensure!(siblings.depth < UI_DEPTH_LIMIT, "UI nesting limit exceeded");
        let content = bindings.element(site, siblings.parent.is_some(), None, self.budget)?;
        let identity = siblings.identity();
        let (id, previous) = self.matcher.resolve(
            &identity,
            siblings.previous,
            content.kind,
            &content.attrs.id,
            self.next_id,
        );
        self.plan.moved |= previous != Some(self.start + self.plan.len);
        self.plan.len += 1;
        self.plan
            .placed
            .push(content.node(id, identity, siblings.parent));
        Ok(previous)
    }

    fn compiled_list(
        &mut self,
        bindings: &mut compose::Bindings<'_>,
        site: SiteRef,
        value: &Value,
        siblings: &mut Children,
        observer: &mut impl Observer,
    ) -> Result<()> {
        let glui_bytecode::Content::Keyed { row, .. } =
            bindings.template.subs[site.sub].sites[site.site].content
        else {
            unreachable!()
        };
        let index = self.start + self.plan.len;
        let previous = self.element(bindings, site, siblings)?;
        let Value::Variant(pair) = value else {
            bail!("expected keyed (items, keys) tuple")
        };
        ensure!(
            pair.tag == glui_bytecode::abi::TUPLE && pair.fields.len() == 2,
            "expected keyed (items, keys) tuple"
        );
        let mut items = pair.fields[0].list_iter()?;
        let mut keys = pair.fields[1].list_iter()?;
        let mut rows = KeyedRows::new(index, previous);
        let count = items.len().min(keys.len()).min(super::MAX_NODES);
        rows.keys.reserve(count);
        // An empty old column cannot retain any ranges. Reserve only the
        // unconditional sites; arms and fragment bodies have variable size.
        if count != 0
            && !previous.is_some_and(|p| self.nodes.get(p + 1).is_some_and(|n| n.parent == Some(p)))
        {
            let fixed = bindings.template.subs[row]
                .sites
                .iter()
                .filter(|site| {
                    matches!(
                        site.content,
                        glui_bytecode::Content::Element { .. }
                            | glui_bytecode::Content::Keyed { .. }
                    )
                })
                .count();
            self.plan
                .placed
                .reserve((count * fixed).min(super::MAX_NODES - self.plan.len));
        }
        let dirty = bindings.deps.rows.templates[&row].captures_dirty;
        loop {
            let (item, key) = match (items.next(), keys.next()) {
                (Some(item), Some(key)) => (item, key),
                (None, None) => return Ok(()),
                _ => bail!("mismatched keyed list lengths"),
            };
            let candidate = rows.take(&mut self.matcher, key)?;
            self.keyed_row(
                candidate,
                RowSource::Compiled {
                    template: row as u32,
                    item: item.clone(),
                },
                dirty,
                |vm| {
                    let base =
                        vm.with_row_budget(|vm| bindings.evaluate_row(vm, row, item, observer))?;
                    Ok((&mut *bindings, &mut *observer, base))
                },
                |builder, (bindings, observer, base), candidate| {
                    let mut root = Children {
                        parent: Some(candidate.parent),
                        previous: candidate.before,
                        depth: siblings.depth + 1,
                        position: None,
                        key: Some(candidate.key),
                    };
                    builder.scope(bindings, row, &mut root, observer)?;
                    bindings.pop_row(row, base);
                    Ok(())
                },
            )?;
        }
    }

    fn visit_children<'a>(
        &mut self,
        items: impl Iterator<Item = &'a Value>,
        parent: usize,
        previous: Option<usize>,
        depth: usize,
    ) -> Result<()> {
        for (position, item) in items.enumerate() {
            self.visit(
                item,
                Identity::Position(position),
                Some(parent),
                previous,
                depth,
                None,
            )?;
        }
        Ok(())
    }

    fn visit(
        &mut self,
        value: &Value,
        identity: Identity,
        parent: Option<usize>,
        previous: Option<usize>,
        depth: usize,
        outer: Option<(&compose::Bindings<'_>, SiteRef)>,
    ) -> Result<()> {
        ensure!(depth < UI_DEPTH_LIMIT, "UI nesting limit exceeded");
        let (content, tag, args) = compose::fragment(value, parent.is_some(), self.budget, outer)?;
        let kind = content.kind;
        let (id, previous) =
            self.matcher
                .resolve(&identity, previous, kind, &content.attrs.id, self.next_id);
        let index = self.start + self.plan.len;
        self.plan.moved |= previous != Some(index);
        self.plan.len += 1;
        self.plan.placed.push(content.node(id, identity, parent));
        if !matches!(kind, Kind::Column | Kind::Row) {
            return Ok(());
        }

        let items = args[0].list_iter()?;
        if tag != ViewTag::Keyed {
            return self.visit_children(items, index, previous, depth + 1);
        }
        let mut rows = KeyedRows::new(index, previous);
        for item in items {
            let candidate = rows.take(&mut self.matcher, item.field(0)?)?;
            let renderer = item.field(1)?;
            self.keyed_row(
                candidate,
                RowSource::Deferred(renderer.clone()),
                false,
                |vm| vm.render_row(renderer),
                |builder, row, candidate| {
                    builder.visit(
                        &row,
                        candidate.key,
                        Some(candidate.parent),
                        candidate.before,
                        depth + 1,
                        None,
                    )
                },
            )?;
        }
        Ok(())
    }

    fn keyed_row<T>(
        &mut self,
        candidate: Candidate,
        source: RowSource,
        captures_dirty: bool,
        render: impl FnOnce(&mut Vm) -> Result<T>,
        place: impl FnOnce(&mut Self, T, Candidate) -> Result<()>,
    ) -> Result<()> {
        if let Some(i) = candidate.before
            && let Some(row) = &self.nodes[i].render
        {
            let old = i..i + row.len;
            if !captures_dirty && row.source.same(&source, self.vm) {
                self.budget.charge_nodes(row.len)?;
                self.budget.charge_bytes(row.bytes)?;
                self.plan.moved |= i != self.start + self.plan.len;
                self.plan.retained.push(Retain {
                    at: self.plan.len,
                    old,
                    parent: candidate.parent,
                });
                self.plan.len += row.len;
                self.budget.profile.count(|c| c.rows_reused += 1);
                return Ok(());
            }
            self.matcher.index_children(i + 1..old.end);
        }

        let row = {
            let _eval = self.budget.profile.enter(super::Stage::RowEval);
            render(self.vm)?
        };
        self.budget.profile.count(|c| c.rows_created += 1);
        let root = self.plan.placed.len();
        let start = self.plan.len;
        let bytes = self.budget.bytes();
        self.budget.charge_bytes(candidate.key_bytes)?;
        place(self, row, candidate)?;
        self.plan.placed[root].render = Some(Row {
            source,
            len: self.plan.len - start,
            bytes: self.budget.bytes() - bytes,
        });
        Ok(())
    }
}
