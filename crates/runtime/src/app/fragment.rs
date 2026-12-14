use std::{
    collections::{HashMap, HashSet, VecDeque},
    ops::Range,
    rc::Rc,
};

use anyhow::{Context, Result, bail, ensure};
use glui_bytecode::{
    Kind,
    abi::{Attribute, UI_DEPTH_LIMIT, ViewTag},
};
use glui_vm::{Value, Vm};

use super::{
    Node, NodeId, Scene,
    budget::{Budget, retained_bytes},
    events::Attributes,
    paint::Painter,
    style::apply_styles,
};

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) enum Identity {
    Root,
    Position(usize),
    Key(i64),
    StringKey(Rc<String>),
}

// Keyed rows are contiguous in preorder. The whole range is immutable until
// its renderer changes, including any nested keyed lists.
pub(super) struct Row {
    renderer: Value,
    len: usize,
    bytes: usize,
}

#[cfg(test)]
impl Row {
    pub(super) fn assert_range(&self, nodes: &[Node]) {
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

pub(super) fn retained_size(mut nodes: &[Node]) -> usize {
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

// Keep ranges separate so retaining a row doesn't reserve space for a Node.
#[derive(Default)]
pub(super) struct Fragment {
    pub(super) placed: Vec<Node>,
    retained: Vec<Retain>,
    moved: bool,
    pub(super) len: usize,
}

struct Reconciler<'a> {
    vm: &'a mut Vm,
    next_id: &'a mut NodeId,
    budget: &'a mut Budget,
    nodes: &'a [Node],
    old: Range<usize>,
    children: HashMap<(usize, Identity), usize>,
    named: HashMap<usize, HashMap<&'a str, NamedSiblings>>,
    plan: Fragment,
}

// Duplicate IDs match in sibling order. Unique IDs need no queue allocation.
struct NamedSiblings {
    first: usize,
    rest: VecDeque<usize>,
}

impl Fragment {
    pub(super) fn plan(
        vm: &mut Vm,
        next_id: &mut NodeId,
        nodes: &[Node],
        old: Range<usize>,
        parent: Option<usize>,
        value: &Value,
        budget: &mut Budget,
    ) -> Result<Self> {
        let previous = (!old.is_empty()).then_some(old.start);
        let mut builder = Reconciler {
            vm,
            next_id,
            budget,
            nodes,
            old,
            children: HashMap::new(),
            named: HashMap::new(),
            plan: Fragment::default(),
        };
        builder.index_children(builder.old.clone());
        // A fragment replaces its site, not the ancestors in the template.
        let depth = std::iter::successors(parent, |&i| nodes[i].parent).count();
        builder.visit(value, Identity::Root, parent, previous, depth)?;
        // Matched keys were consumed. Unmatched rows are disjoint because
        // index_children skips their descendants, including nested lists.
        builder.budget.profile.count(|counts| {
            for &i in builder.children.values() {
                if let Some(row) = &nodes[i].render {
                    counts.rows_removed += nodes[i..i + row.len]
                        .iter()
                        .filter(|node| node.render.is_some())
                        .count() as u64;
                }
            }
        });
        Ok(builder.plan)
    }

    pub(super) fn mount(self, nodes: &mut Vec<Node>) {
        debug_assert!(self.retained.is_empty());
        nodes.extend(self.placed);
    }

    pub(super) fn changed(&self, site: usize, scene: &Scene, vm: &mut Vm) -> bool {
        use super::trace::binding_changed;

        self.moved
            || self.len != scene.range(site).len()
            || self.placed.iter().any(|node| {
                let old = &scene.nodes[scene.index[&node.id]];
                old.parent != node.parent
                || old.text != node.text
                || old.placeholder != node.placeholder
                || old.style != node.style
                || old.attrs != node.attrs
                || binding_changed(vm, old.click.as_ref(), node.click.as_ref())
                || binding_changed(vm, old.input.as_ref(), node.input.as_ref())
                // Handler equality deliberately ignores callbacks for paint.
                || old.attrs.handlers.iter().zip(&node.attrs.handlers).any(|(a, b)| {
                    binding_changed(vm, Some(&a.callback), Some(&b.callback))
                })
            })
    }

    pub(super) fn commit(self, site: usize, scene: &mut Scene, painter: &mut Painter) -> bool {
        let range = scene.range(site);
        let structural = self.moved || self.len != range.len();
        let mut interaction_changed = false;
        // Commits run right-to-left, so the old ID index is still valid here.
        for node in &self.placed {
            if let Some(old) = scene.node(node.id) {
                interaction_changed |= old.attrs.modal != node.attrs.modal
                    || old.attrs.disabled != node.attrs.disabled
                    || old.attrs.anchor.is_some() != node.attrs.anchor.is_some();
                let content_changed = old.text != node.text
                    || old.placeholder != node.placeholder
                    || old.attrs != node.attrs;
                if content_changed || old.style != node.style {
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
        if retained_tail {
            scene.nodes.splice(range.start..old_end, self.placed);
            for row in self.retained {
                let start = range.start + row.at;
                scene.nodes[start].parent = Some(row.parent);
                if start != row.old.start {
                    for node in &mut scene.nodes[start + 1..start + row.old.len()] {
                        let parent = node.parent.as_mut().expect("descendant");
                        *parent = start + (*parent - row.old.start);
                    }
                }
            }
        } else {
            let mut replacement = Vec::with_capacity(self.len);
            let mut old_nodes: Vec<_> = scene.nodes.drain(range.clone()).map(Some).collect();
            let mut placed = self.placed.into_iter();
            for Retain { at, old, parent } in self.retained {
                replacement.extend(placed.by_ref().take(at - replacement.len()));
                let new_start = range.start + at;
                for i in old.clone() {
                    let mut node = old_nodes[i - range.start].take().expect("key used once");
                    node.parent = Some(if i == old.start {
                        parent
                    } else {
                        new_start + (node.parent.expect("descendant") - old.start)
                    });
                    replacement.push(node);
                }
            }
            replacement.extend(placed);
            scene.nodes.splice(range.start..range.start, replacement);
        }
        if self.len != range.len() {
            for offset in &mut scene.offsets[site + 1..] {
                *offset = *offset - range.len() + self.len;
            }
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

impl Reconciler<'_> {
    // Children inside keyed rows aren't needed unless a row is re-rendered.
    fn index_children(&mut self, range: Range<usize>) {
        let mut i = range.start + 1;
        while i < range.end {
            let node = &self.nodes[i];
            let parent = node.parent.expect("fragment descendant");
            if matches!(node.identity, Identity::Position(_)) && !node.attrs.id.is_empty() {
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
                self.children.insert((parent, node.identity.clone()), i);
            }
            i += node.render.as_ref().map_or(1, |row| row.len);
        }
    }

    fn visit(
        &mut self,
        value: &Value,
        identity: Identity,
        parent: Option<usize>,
        previous: Option<usize>,
        depth: usize,
    ) -> Result<()> {
        ensure!(depth < UI_DEPTH_LIMIT, "UI nesting limit exceeded");
        self.budget.charge_nodes(1)?;
        let mut node = value;
        let mut click = None;
        // Most nodes have exactly one style layer. Only stack outer overrides.
        let mut base = None;
        let mut layers = Vec::new();
        let mut decorations = Vec::new();
        let (tag, args) = loop {
            let Value::Variant(v) = node else {
                bail!("expected a glui.Node")
            };
            let tag = ViewTag::decode(v.tag, v.fields.len())
                .context("invalid UI constructor or arity")?;
            match tag {
                ViewTag::Styled => {
                    self.budget.charge_style_work(1)?;
                    if let Some(outer) = base.replace(&v.fields[1]) {
                        layers.push(outer);
                    }
                }
                ViewTag::Handle | ViewTag::Decorated => decorations.push((tag, &v.fields)),
                ViewTag::OnClick => ensure!(
                    click.replace(v.fields[1].clone()).is_none(),
                    "duplicate on_click"
                ),
                _ => break (tag, &v.fields),
            }
            node = &v.fields[0];
        };
        let kind = match tag {
            ViewTag::Column | ViewTag::Keyed => Kind::Column,
            ViewTag::Row => Kind::Row,
            ViewTag::Text => Kind::Text,
            ViewTag::Button => Kind::Button,
            ViewTag::Input => Kind::Input,
            _ => unreachable!(),
        };
        ensure!(
            parent.is_some() || matches!(kind, Kind::Column | Kind::Row),
            "window root must be a row or column"
        );
        let mut attrs = Attributes::default();
        for (tag, fields) in decorations.into_iter().rev() {
            if tag == ViewTag::Handle {
                attrs.listen(fields, self.budget)?;
            } else {
                let Value::Variant(attr) = &fields[1] else {
                    bail!("expected glui.Attribute")
                };
                ensure!(
                    Attribute::decode(attr.tag, attr.fields.len()) == Some(Attribute::Attribute),
                    "invalid glui.Attribute"
                );
                attrs.set(attr.fields[0].text()?, attr.fields[1].text()?, self.budget)?;
            }
        }
        ensure!(
            click.is_none() || kind == Kind::Button,
            "on_click requires a button"
        );
        ensure!(
            kind != Kind::Button
                || click.is_some()
                || attrs.handlers.iter().any(|h| h.name == "click")
                || attrs.disabled,
            "button requires a click handler"
        );
        let style = apply_styles(
            base.into_iter().chain(layers.into_iter().rev()),
            self.budget,
        )?;
        let text = match kind {
            Kind::Text | Kind::Button | Kind::Input => args[0].text()?,
            _ => "",
        };
        if !attrs.spans.is_empty() {
            ensure!(
                kind == Kind::Text && attrs.image.is_empty(),
                "spans require a text node"
            );
            super::paint::validate_spans(text, &attrs.spans)?;
        }
        let (input, placeholder) = if kind == Kind::Input {
            ensure!(
                matches!(args[2], Value::Closure(_)),
                "input requires a change handler"
            );
            click = Some(args[3].clone());
            (Some(args[2].clone()), args[1].text()?)
        } else {
            (None, "")
        };
        self.budget.charge_bytes(text.len() + placeholder.len())?;
        // For ordinary children `previous` is the old parent. Resolve the
        // sibling only after unwrapping decorations, consuming each match once.
        let previous = match identity {
            Identity::Position(_) => previous.and_then(|p| {
                if attrs.id.is_empty() {
                    self.children.remove(&(p, identity.clone()))
                } else {
                    let named = self.named.get_mut(&p)?;
                    let siblings = named.get_mut(attrs.id.as_str())?;
                    let first = siblings.first;
                    if let Some(next) = siblings.rest.pop_front() {
                        siblings.first = next;
                    } else {
                        named.remove(attrs.id.as_str());
                    }
                    Some(first)
                }
            }),
            _ => previous,
        }
        .filter(|&i| self.nodes[i].kind == kind && self.nodes[i].attrs.id == attrs.id);
        let id = if let Some(i) = previous {
            self.nodes[i].id
        } else {
            let id = *self.next_id;
            *self.next_id += 1;
            id
        };
        let index = self.old.start + self.plan.len;
        self.plan.moved |= previous != Some(index);
        self.plan.len += 1;
        self.plan.placed.push(Node {
            id,
            identity,
            parent,
            kind,
            style,
            text: text.to_owned(),
            placeholder: placeholder.to_owned(),
            click,
            input,
            render: None,
            attrs,
        });
        if !matches!(kind, Kind::Column | Kind::Row) {
            return Ok(());
        }

        let mut keys = HashSet::new();
        for (position, item) in args[0].list_iter()?.enumerate() {
            if tag != ViewTag::Keyed {
                self.visit(
                    item,
                    Identity::Position(position),
                    Some(index),
                    previous,
                    depth + 1,
                )?;
                continue;
            }
            let (key, key_bytes) = match item.field(0)? {
                Value::Text(text) => (Identity::StringKey(text.clone()), text.len()),
                Value::Int(n) => (Identity::Key(*n), 0),
                _ => bail!("expected a string or integer sibling key"),
            };
            ensure!(keys.insert(key.clone()), "duplicate sibling key {key:?}");
            let before = previous.and_then(|p| self.children.remove(&(p, key.clone())));
            let renderer = item.field(1)?;
            if let Some(i) = before
                && let Some(row) = &self.nodes[i].render
            {
                let old = i..i + row.len;
                if self
                    .vm
                    .same_bounded(&row.renderer, renderer, super::REUSE_WORK)
                    == Some(true)
                {
                    self.budget.charge_nodes(row.len)?;
                    self.budget.charge_bytes(row.bytes)?;
                    self.plan.moved |= i != self.old.start + self.plan.len;
                    self.plan.retained.push(Retain {
                        at: self.plan.len,
                        old,
                        parent: index,
                    });
                    self.plan.len += row.len;
                    self.budget.profile.count(|c| c.rows_reused += 1);
                    continue;
                }
                self.index_children(old);
            }
            let row = {
                let _eval = self.budget.profile.enter(super::Stage::RowEval);
                self.vm.render_row(renderer)?
            };
            self.budget.profile.count(|c| c.rows_created += 1);
            let root = self.plan.placed.len();
            let start = self.plan.len;
            let bytes = self.budget.bytes();
            self.budget.charge_bytes(key_bytes)?;
            self.visit(&row, key, Some(index), before, depth + 1)?;
            self.plan.placed[root].render = Some(Row {
                renderer: renderer.clone(),
                len: self.plan.len - start,
                bytes: self.budget.bytes() - bytes,
            });
        }
        Ok(())
    }
}
