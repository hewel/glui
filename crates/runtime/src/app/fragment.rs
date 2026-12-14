use std::{
    collections::{HashMap, HashSet},
    ops::Range,
};

use anyhow::{Context, Result, bail, ensure};
use gleam_ui_bytecode::{Kind, ViewTag};
use gleam_ui_vm::{Value, Vm};

use super::{
    Node, NodeId, Scene,
    budget::{Budget, retained_bytes},
    events::Attributes,
    paint::Painter,
    style::apply_styles,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Identity {
    Root,
    Position(usize),
    Key(i64),
}

// Keyed rows are contiguous in preorder. The whole range is immutable until
// its renderer changes, including any nested keyed lists.
pub(super) struct Row {
    renderer: Value,
    len: usize,
    bytes: usize,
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
    placed: Vec<Node>,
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
    plan: Fragment,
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
            plan: Fragment::default(),
        };
        builder.index_children(builder.old.clone());
        builder.visit(value, Identity::Root, parent, previous, 0)?;
        Ok(builder.plan)
    }

    pub(super) fn mount(self, nodes: &mut Vec<Node>) {
        debug_assert!(self.retained.is_empty());
        nodes.extend(self.placed);
    }

    pub(super) fn commit(self, site: usize, scene: &mut Scene, painter: &mut Painter) -> bool {
        let range = scene.range(site);
        let structural = self.moved || self.len != range.len();
        let mut interaction_changed = false;
        // Commits run right-to-left, so the old ID index is still valid here.
        for node in &self.placed {
            if let Some(old) = scene.node(node.id) {
                interaction_changed |= old.attrs.modal != node.attrs.modal
                    || old.attrs.disabled != node.attrs.disabled;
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

        if self.retained.is_empty() {
            scene.nodes.splice(range.clone(), self.placed);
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
            self.children.insert(
                (node.parent.expect("fragment descendant"), node.identity),
                i,
            );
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
        ensure!(depth < 128, "component nesting limit exceeded");
        self.budget.charge_nodes(1)?;
        let mut node = value;
        let mut click = None;
        // Most nodes have exactly one style layer. Only stack outer overrides.
        let mut base = None;
        let mut layers = Vec::new();
        let mut decorations = Vec::new();
        let (tag, args) = loop {
            let Value::Variant(v) = node else {
                bail!("expected a ui.Node")
            };
            let tag = ViewTag::get(v.tag).context("unknown UI constructor")?;
            ensure!(
                v.fields.len() == ViewTag::ABI[usize::from(v.tag)].1,
                "invalid UI constructor arity"
            );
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
                attrs.set(
                    fields[1].field(0)?.text()?,
                    fields[1].field(1)?.text()?,
                    self.budget,
                )?;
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
        let previous = previous.filter(|&i| self.nodes[i].kind == kind);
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
            let key = if tag == ViewTag::Keyed {
                let key = item.field(0)?.int()?;
                ensure!(keys.insert(key), "duplicate sibling key {key}");
                Identity::Key(key)
            } else {
                Identity::Position(position)
            };
            let before = previous.and_then(|p| self.children.get(&(p, key)).copied());
            if tag != ViewTag::Keyed {
                self.visit(item, key, Some(index), before, depth + 1)?;
                continue;
            }
            let renderer = item.field(1)?;
            if let Some(i) = before
                && let Some(row) = &self.nodes[i].render
            {
                let old = i..i + row.len;
                if self.vm.same(&row.renderer, renderer)? {
                    self.budget.charge_nodes(row.len)?;
                    self.budget.charge_bytes(row.bytes)?;
                    self.plan.moved |= i != self.old.start + self.plan.len;
                    self.plan.retained.push(Retain {
                        at: self.plan.len,
                        old,
                        parent: index,
                    });
                    self.plan.len += row.len;
                    continue;
                }
                self.index_children(old);
            }
            let row = self.vm.render_row(renderer)?;
            let root = self.plan.placed.len();
            let start = self.plan.len;
            let bytes = self.budget.bytes();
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
