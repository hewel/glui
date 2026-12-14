use anyhow::{Result, ensure};

use super::{MAX_NODES, Node, events::Attributes};

const MAX_BYTES: usize = 32 << 20;
const MAX_STYLE_WORK: usize = 1_000_000;

/// Shared by every binding that contributes to a candidate scene.
pub(super) struct Budget {
    nodes: usize,
    bytes: usize,
    attribute_work: usize,
    style_work: usize,
}

impl Budget {
    pub(super) fn new(unchanged_nodes: usize, unchanged_bytes: usize) -> Result<Self> {
        let mut budget = Self {
            nodes: 0,
            bytes: 0,
            attribute_work: MAX_BYTES,
            style_work: MAX_STYLE_WORK,
        };
        budget.charge_nodes(unchanged_nodes)?;
        budget.charge_bytes(unchanged_bytes)?;
        Ok(budget)
    }

    pub(super) fn charge_nodes(&mut self, count: usize) -> Result<()> {
        ensure!(count <= MAX_NODES - self.nodes, "scene node limit exceeded");
        self.nodes += count;
        Ok(())
    }

    pub(super) fn charge_bytes(&mut self, bytes: usize) -> Result<()> {
        self.replace_bytes(0, bytes)
    }

    pub(super) fn replace_bytes(&mut self, previous: usize, next: usize) -> Result<()> {
        let unchanged = self.bytes - previous;
        ensure!(
            next <= MAX_BYTES - unchanged,
            "scene text and attribute byte limit exceeded"
        );
        self.bytes = unchanged + next;
        Ok(())
    }

    pub(super) fn bytes(&self) -> usize {
        self.bytes
    }

    // Overwritten attributes still take work to parse and copy.
    pub(super) fn charge_attribute_work(&mut self, bytes: usize) -> Result<()> {
        ensure!(
            bytes <= self.attribute_work,
            "scene attribute work limit exceeded"
        );
        self.attribute_work -= bytes;
        Ok(())
    }

    pub(super) fn charge_style_work(&mut self, amount: usize) -> Result<()> {
        ensure!(amount <= self.style_work, "scene style work limit exceeded");
        self.style_work -= amount;
        Ok(())
    }
}

pub(super) fn retained_bytes(node: &Node) -> usize {
    node.text.capacity()
        + node.placeholder.capacity()
        + node.style.text_bytes()
        + attribute_bytes(&node.attrs)
}

fn attribute_bytes(attrs: &Attributes) -> usize {
    [
        &attrs.id,
        &attrs.role,
        &attrs.label,
        &attrs.mode,
        &attrs.spans,
        &attrs.scope,
        &attrs.image,
        &attrs.canvas,
        &attrs.font,
        &attrs.direction,
        &attrs.locale,
        &attrs.contrast,
        &attrs.description,
    ]
    .into_iter()
    .map(String::capacity)
    .sum::<usize>()
        + attrs.handlers.capacity() * size_of::<super::events::Handler>()
        + attrs
            .handlers
            .iter()
            .map(|handler| handler.name.capacity())
            .sum::<usize>()
}

#[cfg(test)]
mod tests {
    use glui_bytecode::{Function, Op, Program, Utility, ViewTag};
    use glui_vm::{Value, Vm};

    use super::*;
    use crate::app::{fragment::Fragment, style::apply_styles};

    fn variant(tag: u16, fields: Vec<Value>) -> Value {
        Value::variant(tag, fields).unwrap()
    }

    fn list(values: Vec<Value>) -> Value {
        Value::sequence(values).unwrap()
    }

    fn runtime() -> (Vm, Value) {
        let function = |name: &str, arity, registers, code| Function {
            name: name.into(),
            arity,
            registers,
            code,
            locations: vec![],
        };
        let mut vm = Vm::new(Program {
            functions: vec![
                function("init", 0, 1, vec![Op::Closure(0, 2, vec![]), Op::Return(0)]),
                function("update", 2, 2, vec![Op::Return(0)]),
                function(
                    "row",
                    0,
                    1,
                    vec![
                        Op::Text(0, "retained".into()),
                        Op::MakeVariant(0, ViewTag::Text as u16, vec![0]),
                        Op::List(0, vec![0], None),
                        Op::MakeVariant(0, ViewTag::Column as u16, vec![0]),
                        Op::Return(0),
                    ],
                ),
            ],
            init: 0,
            update: 1,
            slots: vec![],
            effects: false,
            subscriptions: None,
            model_schema: String::new(),
        })
        .unwrap();
        let render = vm.call(0, &[]).unwrap();
        (vm, render)
    }

    #[test]
    fn repeated_fragments_charge_text_placeholders_and_attributes() {
        let (mut vm, callback) = runtime();
        let input = variant(
            ViewTag::Input as u16,
            vec![
                Value::string("value"),
                Value::string("hint"),
                callback,
                Value::Int(0),
            ],
        );
        let decorated = variant(
            ViewTag::Decorated as u16,
            vec![
                input,
                variant(0, vec![Value::string("icon"), Value::string("help")]),
            ],
        );
        let styled = variant(
            ViewTag::Styled as u16,
            vec![
                decorated,
                list(vec![variant(
                    Utility::Token as u16,
                    vec![Value::string("accent"), Value::Int(0)],
                )]),
            ],
        );
        let view = variant(ViewTag::Column as u16, vec![list(vec![styled])]);
        let cost = "value".len() + "hint".len() + "icon:help".len() + "accent".len();
        let mut budget = Budget::new(0, MAX_BYTES - 2 * cost + 1).unwrap();

        let mut id = 0;
        Fragment::plan(&mut vm, &mut id, &[], 0..0, None, &view, &mut budget).unwrap();
        let err = Fragment::plan(&mut vm, &mut id, &[], 0..0, None, &view, &mut budget)
            .err()
            .expect("two copies exceed the scene budget");
        assert_eq!(
            err.to_string(),
            "scene text and attribute byte limit exceeded"
        );
    }

    #[test]
    fn expensive_equal_models_invalidate_slots_and_render_keyed_rows_without_user_work() {
        use crate::app::{Dependencies, Scene, paint::Painter};

        let (vm, _) = runtime();
        let mut program = vm.program().clone();
        program.functions[1].code = vec![Op::Closure(0, 2, vec![0, 1]), Op::Return(0)];
        program.functions[2].arity = 2;
        program.functions[2].registers = 2;
        program.functions[2].code[0] = Op::Move(0, 1);
        let mut vm = Vm::new(program).unwrap();
        let model = || variant(0, vec![Value::string("x".repeat(1_100_000)), Value::Int(1)]);
        let (old, new) = (model(), model());
        let mut deps = Dependencies {
            whole: vec![0],
            fields: [(0, vec![1]), (1, vec![2])].into(),
            ..Default::default()
        };
        deps.schedule(&mut vm, &old, &new).unwrap();
        assert_eq!(deps.dirty, [0, 1]);

        let mut scene = Scene::default();
        let mut id = 1;
        let mut painter = Painter::default();
        for (model, label) in [(&old, "before"), (&new, "after")] {
            let renderer = vm.call(1, &[model, &Value::string(label)]).unwrap();
            let view = variant(
                ViewTag::Keyed as u16,
                vec![list(vec![variant(0, vec![Value::Int(1), renderer])])],
            );
            let plan = Fragment::plan(
                &mut vm,
                &mut id,
                &scene.nodes,
                0..scene.nodes.len(),
                None,
                &view,
                &mut Budget::new(0, 0).unwrap(),
            )
            .unwrap();
            if scene.nodes.is_empty() {
                plan.mount(&mut scene.nodes);
                scene.offsets = vec![0, scene.nodes.len()];
                scene.reindex();
                assert_eq!(scene.nodes[2].text, "before");
            } else {
                plan.commit(0, &mut scene, &mut painter);
            }
        }
        assert_eq!(scene.nodes[2].text, "after");
        let text = || Value::string("x".repeat(990_000));
        assert!(vm.same(&text(), &text()).unwrap());
    }

    #[test]
    fn reused_keyed_subtrees_still_consume_scene_nodes_and_bytes() {
        let (mut vm, renderer) = runtime();
        let view = variant(
            ViewTag::Keyed as u16,
            vec![list(vec![variant(0, vec![Value::Int(123), renderer])])],
        );
        let mut id = 0;
        let mut nodes = Vec::new();
        let mut budget = Budget::new(0, 0).unwrap();
        Fragment::plan(&mut vm, &mut id, &[], 0..0, None, &view, &mut budget)
            .unwrap()
            .mount(&mut nodes);

        for (base_nodes, base_bytes, message) in [
            (MAX_NODES - 2, 0, "scene node limit exceeded"),
            (
                0,
                MAX_BYTES - "retained".len() + 1,
                "scene text and attribute byte limit exceeded",
            ),
        ] {
            let mut budget = Budget::new(base_nodes, base_bytes).unwrap();
            let err = Fragment::plan(
                &mut vm,
                &mut id,
                &nodes,
                0..nodes.len(),
                None,
                &view,
                &mut budget,
            )
            .err()
            .expect("retention must still fit the candidate scene");
            assert_eq!(err.to_string(), message);
        }
    }

    #[test]
    fn inserting_and_reordering_rows_preserves_descendant_identity_and_budget() {
        use crate::app::{Scene, fragment::retained_size, paint::Painter};

        let (mut vm, renderer) = runtime();
        let keyed = |keys: &[i64]| {
            let rows = keys
                .iter()
                .map(|&key| variant(0, vec![Value::Int(key), renderer.clone()]))
                .collect();
            variant(ViewTag::Keyed as u16, vec![list(rows)])
        };
        let mut scene = Scene::default();
        let mut id = 1;
        let mut painter = Painter::default();
        for keys in [&[1, 2][..], &[2, 3, 1], &[3, 1], &[3, 1]] {
            let mut budget = Budget::new(0, 0).unwrap();
            let plan = Fragment::plan(
                &mut vm,
                &mut id,
                &scene.nodes,
                0..scene.nodes.len(),
                None,
                &keyed(keys),
                &mut budget,
            )
            .unwrap();
            if scene.nodes.is_empty() {
                plan.mount(&mut scene.nodes);
                scene.offsets = vec![0, scene.nodes.len()];
            } else {
                plan.commit(0, &mut scene, &mut painter);
            }
            scene.reindex();
            assert_eq!(scene.range(0).len(), 1 + 2 * keys.len());
            assert_eq!(retained_size(&scene.nodes), keys.len() * "retained".len());
            assert_eq!(budget.bytes(), retained_size(&scene.nodes));
            for (position, &key) in keys.iter().enumerate() {
                let row = 1 + 2 * position;
                let child = &scene.nodes[row + 1];
                assert_eq!(child.id, 2 * key as u64 + 1);
                assert_eq!(child.parent, Some(row));
                assert_eq!(scene.nodes[row].parent, Some(0));
            }
        }
    }

    #[test]
    fn wrapped_fragments_count_elements_including_template_ancestors() {
        use glui_bytecode::abi::{Attribute, UI_DEPTH_LIMIT};
        let (mut vm, callback) = runtime();
        let mut view = variant(
            ViewTag::OnClick as u16,
            vec![
                variant(ViewTag::Button as u16, vec![Value::string("leaf")]),
                Value::Int(1),
            ],
        );
        let attr = variant(
            Attribute::Attribute as u16,
            vec![Value::string("label"), Value::string("layer")],
        );
        let styles = list(vec![variant(Utility::Padding as u16, vec![Value::Int(1)])]);
        for _ in 1..UI_DEPTH_LIMIT {
            view = variant(ViewTag::Column as u16, vec![list(vec![view])]);
            view = variant(ViewTag::Styled as u16, vec![view, styles.clone()]);
            view = variant(ViewTag::Decorated as u16, vec![view, attr.clone()]);
            view = variant(
                ViewTag::Handle as u16,
                vec![
                    view,
                    Value::string("click"),
                    Value::Bool(false),
                    callback.clone(),
                ],
            );
        }
        let mut nodes = vec![];
        let mut id = 0;
        Fragment::plan(
            &mut vm,
            &mut id,
            &[],
            0..0,
            None,
            &view,
            &mut Budget::new(0, 0).unwrap(),
        )
        .unwrap()
        .mount(&mut nodes);
        assert_eq!(nodes.len(), UI_DEPTH_LIMIT);
        assert_eq!(nodes.last().unwrap().text, "leaf");
        let error = Fragment::plan(
            &mut vm,
            &mut id,
            &nodes,
            1..nodes.len(),
            Some(0),
            &view,
            &mut Budget::new(1, 0).unwrap(),
        )
        .err()
        .expect("an extra static parent exceeds the path limit");
        assert_eq!(error.to_string(), "UI nesting limit exceeded");
    }

    #[test]
    fn incremental_fragments_match_fresh_mounts() {
        use crate::app::{Scene, paint::Painter};
        let (mut vm, renderer) = runtime();
        let mut scene = Scene::default();
        let mut painter = Painter::default();
        let mut id = 1;
        for keys in [&["a", "b"][..], &["b", "c", "a"], &["c"], &[], &["a", "c"]] {
            let rows = keys
                .iter()
                .map(|key| {
                    variant(
                        glui_bytecode::abi::TUPLE,
                        vec![Value::string(*key), renderer.clone()],
                    )
                })
                .collect();
            let mut children = vec![variant(ViewTag::Keyed as u16, vec![list(rows)])];
            for key in keys {
                let text = variant(ViewTag::Text as u16, vec![Value::string(*key)]);
                let style = variant(Utility::Gap as u16, vec![Value::Int(keys.len() as i64)]);
                children.push(variant(
                    ViewTag::Styled as u16,
                    vec![text, list(vec![style])],
                ));
            }
            let value = variant(ViewTag::Column as u16, vec![list(children)]);
            let plan = Fragment::plan(
                &mut vm,
                &mut id,
                &scene.nodes,
                0..scene.nodes.len(),
                None,
                &value,
                &mut Budget::new(0, 0).unwrap(),
            )
            .unwrap();
            if scene.nodes.is_empty() {
                plan.mount(&mut scene.nodes);
                scene.offsets = vec![0, scene.nodes.len()];
            } else {
                plan.commit(0, &mut scene, &mut painter);
            }
            scene.reindex();
            let mut fresh = vec![];
            Fragment::plan(
                &mut vm,
                &mut 1,
                &[],
                0..0,
                None,
                &value,
                &mut Budget::new(0, 0).unwrap(),
            )
            .unwrap()
            .mount(&mut fresh);
            assert_eq!(scene.nodes.len(), fresh.len());
            for (a, b) in scene.nodes.iter().zip(fresh) {
                assert_eq!(
                    (a.parent, a.kind, &a.identity, &a.text),
                    (b.parent, b.kind, &b.identity, &b.text)
                );
                assert!(a.style == b.style && a.attrs == b.attrs);
            }
        }
    }

    #[test]
    fn repeated_style_rule_subtrees_share_the_work_budget_between_bindings() {
        let mut rules = list(vec![variant(Utility::Gap as u16, vec![Value::Int(2)])]);
        for _ in 0..3 {
            let hover = variant(Utility::Hover as u16, vec![rules]);
            rules = list(vec![hover; 2]);
        }
        let mut budget = Budget::new(0, 0).unwrap();
        budget.style_work = 40;

        let style = apply_styles([&rules], &mut budget).unwrap();
        let resolved = style.resolve(None, glui_bytecode::StyleRule::HOVER, 300.0, false);
        assert_eq!((resolved.gap_x, resolved.gap_y), (2.0, 2.0));
        let err = apply_styles([&rules], &mut budget)
            .err()
            .expect("shared rule visits exhaust the turn-wide budget");
        assert_eq!(err.to_string(), "scene style work limit exceeded");
    }
}
