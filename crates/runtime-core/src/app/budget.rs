use anyhow::{Result, ensure};

use super::{MAX_NODES, Node, events::Attributes};

pub const MAX_BYTES: usize = 32 << 20;
pub const MAX_STYLE_WORK: usize = 1_000_000;

/// Shared by every binding that contributes to a candidate scene.
pub struct Budget {
    pub profile: super::FrameProfile,
    nodes: usize,
    bytes: usize,
    attribute_work: usize,
    style_work: usize,
}

impl Budget {
    pub fn unchanged(
        scene: &super::Scene,
        layout: &[super::CompiledScope],
        targets: &[super::Target],
        frontier: &[(usize, glui_vm::Value)],
    ) -> Result<Self> {
        use super::Target;
        let mut count = scene.nodes.len();
        let mut bytes = scene.bytes;
        for (site, group) in super::scope::groups(scene, layout, targets, frontier) {
            let has = |predicate: fn(Target) -> bool| {
                group.iter().any(|&(slot, _)| predicate(targets[slot]))
            };
            if has(Target::structural) {
                let nodes = &scene.nodes[scene.structural_span(layout, site)];
                count -= nodes.len();
                bytes -= super::fragment::retained_size(nodes);
            } else if scene.modifiers.contains_key(&site)
                || has(|t| matches!(t, Target::Modifier { .. }))
            {
                count -= 1;
                bytes -= retained_bytes(&scene.nodes[scene.start(site)]);
            } else if has(|t| matches!(t, Target::Label(_))) {
                bytes -= scene.nodes[scene.start(site)].text.len();
            }
        }
        Self::new(count, bytes)
    }
    pub fn new(unchanged_nodes: usize, unchanged_bytes: usize) -> Result<Self> {
        let mut budget = Self {
            profile: Default::default(),
            nodes: 0,
            bytes: 0,
            attribute_work: MAX_BYTES,
            style_work: MAX_STYLE_WORK,
        };
        budget.charge_nodes(unchanged_nodes)?;
        budget.charge_bytes(unchanged_bytes)?;
        Ok(budget)
    }

    pub fn charge_nodes(&mut self, count: usize) -> Result<()> {
        ensure!(count <= MAX_NODES - self.nodes, "scene node limit exceeded");
        self.nodes += count;
        Ok(())
    }

    pub fn charge_bytes(&mut self, bytes: usize) -> Result<()> {
        self.replace_bytes(0, bytes)
    }

    pub fn replace_bytes(&mut self, previous: usize, next: usize) -> Result<()> {
        let unchanged = self.bytes - previous;
        ensure!(
            next <= MAX_BYTES - unchanged,
            "scene text and attribute byte limit exceeded"
        );
        self.bytes = unchanged + next;
        Ok(())
    }

    pub fn bytes(&self) -> usize {
        self.bytes
    }

    // Overwritten attributes still take work to parse and copy.
    pub fn charge_attribute_work(&mut self, bytes: usize) -> Result<()> {
        ensure!(
            bytes <= self.attribute_work,
            "scene attribute work limit exceeded"
        );
        self.attribute_work -= bytes;
        Ok(())
    }

    pub fn remaining_style_work(&self) -> usize {
        self.style_work
    }

    pub fn charge_style_work(&mut self, amount: usize) -> Result<()> {
        ensure!(amount <= self.style_work, "scene style work limit exceeded");
        self.style_work -= amount;
        Ok(())
    }
}

pub fn retained_bytes(node: &Node) -> usize {
    node.text.capacity()
        + node.attrs.surface().map_or(0, |s| s.bytes())
        + node.placeholder.capacity()
        + node.style.text_bytes()
        + attribute_bytes(&node.attrs)
}

fn attribute_bytes(attrs: &Attributes) -> usize {
    let hot = attrs.id.capacity()
        + attrs.handlers.capacity() * size_of::<super::events::Handler>()
        + attrs
            .handlers
            .iter()
            .map(|handler| handler.name.capacity())
            .sum::<usize>();
    let Some(extra) = attrs.extra() else {
        return hot;
    };
    hot + [
        &extra.layer_parent,
        &extra.layer_trigger,
        &extra.role,
        &extra.label,
        &extra.mode,
        &extra.spans,
        &extra.scope,
        &extra.image,
        &extra.canvas,
        &extra.font,
        &extra.direction,
        &extra.locale,
        &extra.contrast,
        &extra.description,
        &extra.a11y_labelled_by,
        &extra.a11y_described_by,
        &extra.a11y_controls,
        &extra.a11y_active_descendant,
    ]
    .into_iter()
    .map(String::capacity)
    .sum::<usize>()
        + extra
            .anchor
            .as_ref()
            .map_or(0, |(target, _)| target.bytes())
}

#[cfg(test)]
mod tests {
    mod differential;
    use glui_bytecode::{FragmentShape, Function, Op, Program, Utility, ViewTag};
    use glui_vm::{Value, Vm};

    use super::*;
    use crate::app::{
        CompiledScope, ScopeState, SiteRef,
        fragment::Fragment,
        style::{StyleLayer, apply_styles},
    };

    fn fragment_layout() -> Vec<CompiledScope> {
        use glui_bytecode::{Content, Site, SubTemplate, Template};
        CompiledScope::compile(&Template {
            subs: vec![SubTemplate {
                sites: vec![Site {
                    parent: None,
                    content: Content::Fragment {
                        slot: 0,
                        shape: FragmentShape::Node,
                    },
                    modifiers: vec![],
                }],
                ..Default::default()
            }],
            ..Default::default()
        })
    }

    fn fragment_scopes(end: usize) -> Vec<Option<ScopeState>> {
        vec![Some(ScopeState {
            offsets: vec![0, end],
            ..Default::default()
        })]
    }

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
    fn handler_only_attributes_charge_storage_without_cold_fields() {
        let (_, callback) = runtime();
        let mut attrs = Attributes::default();
        let mut budget = Budget::new(0, 0).unwrap();
        attrs
            .listen(Ok("click"), false, &callback, &mut budget)
            .unwrap();
        assert!(attrs.extra().is_none());
        assert_eq!(
            attribute_bytes(&attrs),
            size_of::<crate::app::events::Handler>() + 5
        );
        assert_eq!(budget.bytes(), attribute_bytes(&attrs));
    }

    #[test]
    fn cold_payloads_use_the_same_limit_when_retained_or_replaced() {
        let mut attrs = Attributes::default();
        let mut budget = Budget::new(0, 0).unwrap();
        for (key, value) in [
            ("id", "id"),
            ("role", "button"),
            ("layer_parent", "outer"),
            ("layer_trigger", "open"),
            ("label", "label"),
            ("mode", "password"),
            ("spans", "v1;1,b"),
            ("scope", "group"),
            ("icon", "ok"),
            (
                "canvas",
                "v1 contain 10 10\nfill evenodd solid 255 M 0 0 L 10 10 L 0 10 Z",
            ),
            ("font", "Mono"),
            ("direction", "ltr"),
            ("locale", "en"),
            ("contrast", "normal"),
            ("description", "help"),
            ("anchor", "top,start,0,0,true,true,id:target"),
        ] {
            attrs.set(key, value, &mut budget).unwrap();
            assert_eq!(attribute_bytes(&attrs), budget.bytes(), "{key}");
        }
        assert_eq!(attrs.image, "icon:ok");
        let mut full = Budget::new(0, MAX_BYTES - budget.bytes()).unwrap();
        full.charge_bytes(attribute_bytes(&attrs)).unwrap();
        assert!(attrs.set("label", "longer", &mut full).is_err());
        attrs.set("label", "short", &mut full).unwrap();
        assert_eq!(full.bytes(), MAX_BYTES);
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
        Fragment::plan(
            &mut vm,
            &mut id,
            &[],
            0..0,
            None,
            FragmentShape::Node,
            &view,
            &mut budget,
            None,
        )
        .unwrap();
        let err = Fragment::plan(
            &mut vm,
            &mut id,
            &[],
            0..0,
            None,
            FragmentShape::Node,
            &view,
            &mut budget,
            None,
        )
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
        deps.schedule(
            &mut vm,
            &old,
            &new,
            &Default::default(),
            &Default::default(),
            &mut (),
        )
        .unwrap();
        assert_eq!(deps.dirty, [0, 1]);

        let layout = fragment_layout();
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
                FragmentShape::Node,
                &view,
                &mut Budget::new(0, 0).unwrap(),
                None,
            )
            .unwrap();
            if scene.nodes.is_empty() {
                plan.mount(&mut scene.nodes);
                scene.scopes = fragment_scopes(scene.nodes.len());
                scene.reindex();
                assert_eq!(scene.nodes[2].text, "before");
            } else {
                plan.commit(SiteRef::root(0), &layout, &mut scene, &mut painter);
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
        Fragment::plan(
            &mut vm,
            &mut id,
            &[],
            0..0,
            None,
            FragmentShape::Node,
            &view,
            &mut budget,
            None,
        )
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
                FragmentShape::Node,
                &view,
                &mut budget,
                None,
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
        let layout = fragment_layout();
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
                FragmentShape::Node,
                &keyed(keys),
                &mut budget,
                None,
            )
            .unwrap();
            if scene.nodes.is_empty() {
                plan.mount(&mut scene.nodes);
                scene.scopes = fragment_scopes(scene.nodes.len());
            } else {
                plan.commit(SiteRef::root(0), &layout, &mut scene, &mut painter);
            }
            scene.reindex();
            assert_eq!(scene.own_range(SiteRef::root(0)).len(), 1 + 2 * keys.len());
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
            FragmentShape::Node,
            &view,
            &mut Budget::new(0, 0).unwrap(),
            None,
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
            FragmentShape::Node,
            &view,
            &mut Budget::new(1, 0).unwrap(),
            None,
        )
        .err()
        .expect("an extra static parent exceeds the path limit");
        assert_eq!(error.to_string(), "UI nesting limit exceeded");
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

        let style = apply_styles([StyleLayer::Dynamic(&rules)], &mut budget).unwrap();
        let resolved = style.resolve(None, glui_bytecode::StyleRule::HOVER, 300.0, false);
        assert_eq!((resolved.gap_x, resolved.gap_y), (2.0, 2.0));
        let err = apply_styles([StyleLayer::Dynamic(&rules)], &mut budget)
            .err()
            .expect("shared rule visits exhaust the turn-wide budget");
        assert_eq!(err.to_string(), "scene style work limit exceeded");
    }
}
