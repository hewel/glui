use std::{
    collections::{HashMap, HashSet},
    ops::Range,
};

use anyhow::{Context, Result, bail, ensure};
use ui_bytecode::{Kind, ViewTag};
use ui_vm::{Value, Vm};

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

// Retained ranges borrow no scene storage: we can prepare several fragments
// transactionally, then move unchanged subtrees without cloning text or handlers.
enum Edit {
    Place(Node),
    Retain { old: Range<usize>, parent: usize },
}

#[derive(Default)]
pub(super) struct Fragment {
    edits: Vec<Edit>,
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
        let children = old
            .clone()
            .skip(1)
            .map(|i| {
                let node = &nodes[i];
                (
                    (node.parent.expect("fragment descendant"), node.identity),
                    i,
                )
            })
            .collect();
        let previous = (!old.is_empty()).then_some(old.start);
        let mut builder = Reconciler {
            vm,
            next_id,
            budget,
            nodes,
            old,
            children,
            plan: Fragment::default(),
        };
        builder.visit(value, Identity::Root, parent, previous, None, 0)?;
        Ok(builder.plan)
    }

    pub(super) fn mount(self, nodes: &mut Vec<Node>) {
        for edit in self.edits {
            let Edit::Place(node) = edit else {
                unreachable!("first mount has no old rows")
            };
            nodes.push(node);
        }
    }

    pub(super) fn commit(self, site: usize, scene: &mut Scene, painter: &mut Painter) -> bool {
        let range = scene.range(site);
        let mut at = range.start;
        let same_order = self.len == range.len()
            && self.edits.iter().all(|edit| match edit {
                Edit::Place(node) => {
                    let old = &scene.nodes[at];
                    at += 1;
                    old.id == node.id && old.parent == node.parent
                }
                Edit::Retain { old, parent } => {
                    let same = at == old.start && scene.nodes[at].parent == Some(*parent);
                    at += old.len();
                    same
                }
            });
        if same_order {
            let mut interaction_changed = false;
            let mut at = range.start;
            for edit in self.edits {
                match edit {
                    Edit::Retain { old, .. } => at += old.len(),
                    Edit::Place(node) => {
                        let previous = &mut scene.nodes[at];
                        interaction_changed |= previous.attrs.modal != node.attrs.modal
                            || previous.attrs.disabled != node.attrs.disabled;
                        if previous.style != node.style
                            || previous.text != node.text
                            || previous.placeholder != node.placeholder
                            || previous.attrs != node.attrs
                        {
                            painter.invalidate(node.id);
                        }
                        *previous = node;
                        at += 1;
                    }
                }
            }
            return interaction_changed;
        }

        let mut replacement = Vec::with_capacity(self.len);
        let mut old_nodes: Vec<_> = scene.nodes.drain(range.clone()).map(Some).collect();
        for edit in self.edits {
            match edit {
                Edit::Place(node) => {
                    painter.invalidate(node.id);
                    replacement.push(node);
                }
                Edit::Retain { old, parent } => {
                    let new_start = range.start + replacement.len();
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
            }
        }
        if self.len != range.len() {
            for offset in &mut scene.offsets[site + 1..] {
                *offset = *offset - range.len() + self.len;
            }
            for node in &mut scene.nodes[range.start..] {
                if let Some(p) = &mut node.parent
                    && *p >= range.end
                {
                    *p = *p - range.len() + self.len;
                }
            }
        }
        scene.nodes.splice(range.start..range.start, replacement);
        true
    }
}

impl Reconciler<'_> {
    fn visit(
        &mut self,
        value: &Value,
        identity: Identity,
        parent: Option<usize>,
        previous: Option<usize>,
        render: Option<Value>,
        depth: usize,
    ) -> Result<()> {
        ensure!(depth < 128, "component nesting limit exceeded");
        self.budget.charge_nodes(1)?;
        let mut node = value;
        let mut click = None;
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
                    layers.push(&v.fields[1]);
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
        let style = apply_styles(layers.into_iter().rev(), self.budget)?;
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
        self.plan.len += 1;
        self.plan.edits.push(Edit::Place(Node {
            id,
            identity,
            parent,
            kind,
            style,
            text: text.to_owned(),
            placeholder: placeholder.to_owned(),
            click,
            input,
            render,
            attrs,
        }));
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
                self.visit(item, key, Some(index), before, None, depth + 1)?;
                continue;
            }
            let renderer = item.field(1)?;
            if let Some(i) = before
                && let Some(old_render) = &self.nodes[i].render
                && self.vm.same(old_render, renderer)?
            {
                let mut end = i + 1;
                let mut bytes = retained_bytes(&self.nodes[i]);
                while end < self.old.end && self.nodes[end].parent.is_some_and(|p| p >= i) {
                    bytes += retained_bytes(&self.nodes[end]);
                    end += 1;
                }
                self.budget.charge_nodes(end - i)?;
                self.budget.charge_bytes(bytes)?;
                self.plan.edits.push(Edit::Retain {
                    old: i..end,
                    parent: index,
                });
                self.plan.len += end - i;
                continue;
            }
            let row = self.vm.apply(renderer, &[])?;
            self.visit(
                &row,
                key,
                Some(index),
                before,
                Some(renderer.clone()),
                depth + 1,
            )?;
        }
        Ok(())
    }
}
