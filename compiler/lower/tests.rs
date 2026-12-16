use super::{super::view::View, *};
use crate::{
    ast::{TypedExpr as Expr, TypedStatement},
    build::Origin,
    type_::tests::compile_module,
};
use serde_json::{Value, json};

const UI: &str = r#"
pub type Node {
  Text(String)
  Button(String)
  Column(List(Node))
  Row(List(Node))
  Styled(Node, List(Int))
  OnClick(Node, Int)
  Decorated(Node, Int)
  Handle(Node, Int)
  Input(String, String, fn(String) -> Int, Int)
  Surface(String, String, BitArray)
}
pub fn surface(kind, key, props) { Surface(kind, key, props) }
"#;

fn example(source: &str) -> Module {
    module(
        "example",
        source,
        vec![
            ("glui", "glui", UI),
            (
                "gleam_stdlib",
                "gleam/int",
                "pub fn to_string(_: Int) { \"\" }",
            ),
        ],
    )
}

fn module(name: &str, source: &str, deps: Vec<(&str, &str, &str)>) -> Module {
    let ast =
        compile_module(name, source, None, deps).expect("the test app itself must type check");
    Module {
        name: ast.name.clone(),
        code: source.into(),
        mtime: std::time::SystemTime::UNIX_EPOCH,
        input_path: "src/example.gleam".into(),
        origin: Origin::Src,
        ast,
        extra: Default::default(),
        dependencies: Vec::new(),
    }
}

fn model_projection(project: bool) -> Projection {
    if project {
        Projection::Total
    } else {
        Projection::Unproven
    }
}

fn emit<'a>(entry: &'a Module, task: &Task<'a>, project_model: bool) -> (Function, Slot) {
    let view = find_function(entry, "view").unwrap();
    let mut source = task.slot.module;
    let (mut functions, mut slots) = emit_jobs(
        Worklist::new(&[entry]),
        view,
        std::slice::from_ref(task),
        model_projection(project_model),
        &mut source,
        None,
    )
    .unwrap();
    (functions.swap_remove(0), slots.pop().unwrap())
}

fn report(source: &str, project_model: bool) -> Value {
    lower(&example(source), project_model).1
}

fn lower(entry: &Module, project_model: bool) -> (Vec<Function>, Value) {
    lower_modules(&[entry], project_model)
}

fn lower_modules(modules: &[&Module], project_model: bool) -> (Vec<Function>, Value) {
    let entry = modules[0];
    let view = find_function(entry, "view").unwrap();
    let mut source = entry;
    let mut report = Report::default();
    let (template, tasks) = View::analyze(entry, view, false, modules)
        .unwrap()
        .emit(Some(&mut report));
    let (functions, slots) = emit_jobs(
        Worklist::new(modules),
        view,
        &tasks,
        model_projection(project_model),
        &mut source,
        Some(&mut report),
    )
    .unwrap();
    (functions, report.json(entry, &template, &slots))
}

fn keyed_example(source: &str) -> (Vec<Function>, Value) {
    let ui = format!(
        r#"{UI}
pub fn keyed_list(items _: List(a), key _: fn(a) -> Int, render _: fn(a) -> Node) {{ Column([]) }}
pub fn keyed_list_by(items _: List(a), key _: fn(a) -> String, render _: fn(a) -> Node) {{ Column([]) }}
pub fn id(node: Node, _: String) {{ node }}
"#
    );
    let sdk = module("glui", &ui, vec![]);
    let entry = module("example", source, vec![("glui", "glui", &ui)]);
    lower_modules(&[&entry, &sdk], true)
}

#[test]
fn lifecycle_is_a_binding_on_the_element_or_fragment_root() {
    let ui = r#"
pub type MotionPreference { RespectSystem ForceReduced }
pub type Lifecycle { Shown(Int, MotionPreference) Leaving(Int, MotionPreference, fn(Int) -> Int) }
pub type Node { Column(List(Node)) Surface(String, String, BitArray) WithLifecycle(Node, Lifecycle) }
pub fn lifecycle(node, binding) { WithLifecycle(node, binding) }
"#;
    let entry = module(
        "example",
        r#"
import glui
pub fn view(g: Int) {
  glui.lifecycle(
    glui.Column([
      glui.WithLifecycle(glui.Surface("grid", "key", <<>>), glui.Shown(g, glui.RespectSystem)),
    ]),
    glui.Leaving(g, glui.ForceReduced, fn(token) { token + 1 }),
  )
}"#,
        vec![("glui", "glui", ui)],
    );
    let view = find_function(&entry, "view").unwrap();
    let (template, tasks) = View::analyze(&entry, view, false, &[&entry])
        .unwrap()
        .emit(None);
    let sites = &template.subs[0].sites;
    assert_eq!(sites.len(), 2);
    assert!(matches!(
        sites[0].content,
        glui_bytecode::Content::Element { .. }
    ));
    assert!(matches!(
        sites[1].content,
        glui_bytecode::Content::Fragment { .. }
    ));
    for site in sites {
        let [glui_bytecode::Modifier::Lifecycle(slot)] = site.modifiers.as_slice() else {
            panic!("missing lifecycle binding");
        };
        assert!(matches!(
            tasks[*slot].kind,
            super::super::view::TaskKind::Lifecycle
        ));
    }
    let (_, report) = lower(&entry, false);
    assert_eq!(report["summary"]["fragments"], 1);

    // In a forced fragment the helper and the direct constructor must both
    // survive as wrappers, with the same generation and captured callback.
    let sdk = module("glui", ui, vec![]);
    let modules = [&entry, &sdk];
    let (_, tasks) = View::analyze(&entry, view, true, &modules)
        .unwrap()
        .emit(None);
    let mut source = &entry;
    let (functions, _) = emit_jobs(
        Worklist::new(&modules),
        view,
        &tasks,
        Projection::Unproven,
        &mut source,
        None,
    )
    .unwrap();
    let wrappers = functions
        .iter()
        .flat_map(|f| &f.code)
        .filter(|op| matches!(op, Op::MakeVariant(_, 2, fields) if fields.len() == 2))
        .count();
    assert_eq!(wrappers, 2);
}

#[test]
fn surfaces_keep_fragment_boundaries_and_keyed_row_inputs() {
    let (_, report) = keyed_example(
        r#"
import glui
pub fn view(m: String) {
  glui.Column([
    glui.Text(m),
    glui.surface("pixel", m, <<>>) |> glui.id("preview"),
    glui.keyed_list_by([m], fn(k) { k }, fn(k) { glui.Surface("grid", k, <<>>) }),
  ])
}"#,
    );
    assert_eq!(report["summary"]["fragments"], 2);
    assert_eq!(report["summary"]["keyed_sites"], 1);
    assert_eq!(report["slots"][1]["site"], 2);
    assert_eq!(report["slots"][1]["kind"], "fragment");
    assert_eq!(report["slots"][3]["kind"], "fragment");
    assert_eq!(
        report["slots"][3]["inputs"],
        json!([{"Param":{"owner":1,"index":0}}])
    );
}

#[test]
fn keyed_intervals_separate_key_and_row_captures() {
    let (functions, result) = keyed_example(
        r#"
import glui
pub type Model { Model(items: List(String), prefix: String, draft: String, id: String) }
fn named(x) { glui.Text(x) }
pub fn view(m: Model) {
  let suffix = case m.draft { "" -> "-" x -> x }
  glui.Column([
    case m.id {
      id -> glui.keyed_list_by(render: fn(x) { glui.Text(x <> id <> suffix <> m.draft) },
        key: fn(x) { m.prefix <> x }, items: m.items) |> glui.id(m.id)
    },
    glui.keyed_list_by(m.items, fn(x) { x }, named),
    glui.keyed_list([1], fn(x) { x }, fn(_) { glui.Text("constant") }),
  ])
}
"#,
    );
    let slots = &result["slots"];
    assert_eq!(result["summary"]["keyed_sites"], 3);
    assert_eq!(slots[2]["reads"], json!([0, 1]));
    assert_eq!(slots[2]["inputs"], json!([]));
    let row = result["keyed"]
        .as_array()
        .unwrap()
        .iter()
        .find(|site| site["list"] == 2)
        .unwrap();
    assert_eq!(row["external_model_reads"], json!([2]));
    assert_eq!(
        row["external_inputs"],
        json!([0,{"Param":{"owner":1,"index":0}}])
    );
    assert_eq!(slots[3]["owner"], 2);
    assert_eq!(slots[4]["kind"], "attr");
    assert_eq!(slots[4]["owner"], 1);
    assert_eq!(slots[6]["inputs"], json!([{"Param":{"owner":3,"index":0}}]));
    assert!(
        matches!(functions[5].code.as_slice(), [Op::Field(..), Op::MakeVariant(_, _, args), Op::Return(_)] if args[0] == args[1])
    );
    assert!(
        matches!(functions[7].code.as_slice(), [Op::Int(..), Op::List(..), Op::Closure(_, id, captures), Op::Builtin(_, Builtin::Map, _), Op::MakeVariant(..), Op::Return(_)]
        if captures.is_empty() && matches!(functions[*id as usize].code.as_slice(), [Op::IntToString(..), Op::Return(_)]))
    );
}

#[test]
fn keyed_row_input_limit_includes_the_item() {
    for count in [255, 256] {
        let mut src = String::from("import glui\npub fn view(m: String) {\n");
        for i in 0..count {
            src.push_str(&format!("let s{i} = case m {{ \"\" -> \"!\" _ -> m }}\n"));
        }
        src.push_str(
            "glui.Column([glui.keyed_list_by([m], fn(k) { k }, fn(x) { glui.Text(case [x,",
        );
        for i in 0..count {
            src.push_str(&format!("s{i},"));
        }
        src.push_str("] { [head, ..] -> head _ -> \"\" }) }), glui.Text(m)]) }");
        let (_, report) = keyed_example(&src);
        if count == 255 {
            assert_eq!(
                report["slots"][count + 1]["inputs"]
                    .as_array()
                    .unwrap()
                    .len(),
                256
            );
            assert_eq!(report["summary"]["keyed_sites"], 1);
        } else {
            assert_eq!(report["summary"]["subtemplates"], 1);
            assert_eq!(
                report["fallbacks"][0]["reason"],
                "unsupported_renderer_capture"
            );
            assert_eq!(report["slots"][count + 1]["kind"], "label");
        }
    }
}

#[test]
fn keyed_fallback_rolls_back_row_prefix_and_keeps_siblings() {
    let (_, result) = keyed_example(
        r#"
import glui
fn factory(s) { fn(x) { glui.Text(x <> s) } }
pub fn view(m: String) {
  glui.Column([
    glui.keyed_list_by([m], fn(x) { x }, factory(m)),
    glui.keyed_list_by([m], fn(x) { x }, fn(x) {
      let label = case x { "" -> "none" _ -> m }
      let assert True = label == m
      glui.Text(label)
    }),
    glui.keyed_list_by([m], fn(x) { x }, fn(x) { glui.Text(x) }),
  ])
}
"#,
    );
    assert_eq!(result["fallbacks"][0]["reason"], "indirect_renderer");
    assert_eq!(
        result["fallbacks"][1]["reason"],
        "unsupported_renderer_capture"
    );
    assert_eq!(result["summary"]["subtemplates"], 2);
    assert_eq!(result["keyed"][0]["list"], 2);
    assert_eq!(
        result["slots"][3]["inputs"],
        json!([{"Param":{"owner":1,"index":0}}])
    );
}

#[test]
fn scoped_bindings_preserve_shadowing_and_block_projection() {
    let entry = example(
        r#"
import glui
pub type Model { Model(unused: String, text: String) }
pub fn view(m: Model) {
  glui.Column([glui.Text({
    let x = m
    let x = x.text
    x
  })])
}"#,
    );
    let view = find_function(&entry, "view").unwrap();
    let (_, mut tasks) = View::analyze(&entry, view, false, &[&entry])
        .unwrap()
        .emit(None);
    let [block] = tasks.as_mut_slice() else {
        panic!("expected one label")
    };
    let Expr::Block { statements, .. } = block.slot.expr else {
        panic!("expected block")
    };
    let mut bindings = Vec::new();
    for statement in statements.iter().take(2) {
        let TypedStatement::Assignment(assignment) = statement else {
            panic!("expected let")
        };
        bindings.push(Binding {
            module: &entry,
            assignment,
            input: None,
        });
    }
    assert_ne!(bindings[0].id(), bindings[1].id());
    let TypedStatement::Expression(expr) = statements.last() else {
        panic!("expected x")
    };
    let (expected, block_slot) = emit(&entry, block, true);
    block.slot.expr = expr;
    block.slot.env = ScopeEnv::ScopedExpr(vec![super::super::view::SlotFrame {
        module: &entry,
        bindings: bindings
            .into_iter()
            .map(super::super::view::Local::Let)
            .collect(),
        arguments: vec![],
    }]);
    let (actual, slot) = emit(&entry, block, true);
    assert_eq!(json!(actual), json!(expected));
    assert_eq!(slot.reads, block_slot.reads);
    assert_eq!(slot.reads, Some(vec![1]));
}

#[test]
fn scoped_roots_execute_the_entire_body_even_when_forced() {
    for (body, tail_call) in [
        ("use x <- with_value(m.text)\n  glui.Text(x)", true),
        ("let _ = glui.Text(m.text)", false),
        (
            "let alias = m\n  let assert True = alias.text == \"\"\n  glui.Text(alias.text)",
            false,
        ),
    ] {
        let entry = example(&format!(
            r#"import glui
pub type Model {{ Model(text: String) }}
fn with_value(value, render) {{ render(value) }}
pub fn view(m: Model) {{
  {body}
}}"#
        ));
        let view = find_function(&entry, "view").unwrap();
        for forced in [false, true] {
            let mut report = Report::default();
            let (template, slots) = View::analyze(&entry, view, forced, &[&entry])
                .unwrap()
                .emit(Some(&mut report));
            let [root] = slots.as_slice() else {
                panic!("expected root fragment")
            };
            assert!(matches!(root.slot.env, ScopeEnv::Body(_)));
            let (function, slot) = emit(&entry, root, true);
            assert_eq!(
                matches!(function.code.last(), Some(Op::TailCall(..))),
                tail_call
            );
            assert_eq!(slot.reads, Some(vec![0]));
            let result = report.json(&entry, &template, &[slot]);
            assert_eq!(
                result["fallbacks"][0]["reason"],
                if forced {
                    "forced_fragment"
                } else {
                    "scoped_view"
                }
            );
            assert_eq!(
                result["fallbacks"][0]["source"],
                result["slots"][0]["source"]
            );
        }
    }
}

#[test]
fn derived_parameters_keep_their_own_identity_through_helpers_and_captures() {
    let entry = example(
        r#"import glui
pub type Model { Model(a: String, b: String) }
pub type Pair { Pair(first: String, second: String) }
fn pair(a) { Pair(a, a <> "!") }
fn first(p: Pair) { p.first }
fn twice(x) { glui.Row([glui.Text(x), glui.Text(x)]) }
pub fn view(m: Model) {
  let Pair(_, b) as p = pair(m.a)
  let label = first(p) <> b
  glui.Column([twice(first(pair(label <> m.b))), glui.Text({ let f = fn() { p.second <> label } f() })])
}"#,
    );
    let (functions, result) = lower(&entry, true);
    let slots = result["slots"].as_array().unwrap();
    let deps = slots
        .iter()
        .map(|s| json!([s["kind"], s["reads"], s["inputs"]]))
        .collect::<Vec<_>>();
    assert_eq!(
        json!(deps),
        json!([
            ["derived", [0], []],
            ["derived", [], [0]],
            ["derived", [1], [1]],
            ["label", [], [2]],
            ["label", [], [2]],
            ["label", [], [0, 1]]
        ])
    );
    for (i, slot) in slots.iter().enumerate() {
        assert_eq!(
            usize::from(functions[i].arity),
            1 + slot["inputs"].as_array().unwrap().len()
        );
    }
}

#[test]
fn unproven_calls_are_not_memoized() {
    let result = report(
        r#"import glui
pub type Model { Model(f: fn() -> String) }
fn indirect(m: Model) { m.f() }
pub fn view(m: Model) {
  let s = indirect(m)
  glui.Column([glui.Text(s), glui.Text(s)])
}"#,
        true,
    );
    assert_eq!(result["summary"]["derived_slots"], 0);
    assert_eq!(result["summary"]["root_fragment"], true);
}

#[test]
fn selectors_share_alternative_layout_and_keep_arm_reads_local() {
    let entry = example(
        r#"import glui
pub type Choice { A(String, String) B(String, String) Empty }
pub type Model { Model(choice: Choice, flag: Bool, guard: String, extra: String) }
fn left(c) { c }
fn right(b) { b }
pub fn view(m: Model) {
  let x = m.extra
  let before = x
  glui.Column([
    case left(m.choice), right(m.flag) {
      A(x,y), True | B(y,x), True if y != m.guard -> {
        let value = before <> x <> y
        glui.Row([glui.Text(value), glui.Text(value)])
      }
      _, _ -> glui.Text(x)
    },
    glui.Text(m.guard),
  ])
}"#,
    );
    let (functions, result) = lower(&entry, true);
    let selector = &functions[1];
    let calls: Vec<_> = selector
        .code
        .iter()
        .filter_map(|op| match op {
            Op::Call(_, id, _) => Some(functions[usize::from(*id)].name.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(calls, ["example.left", "example.right"]);
    let variants: Vec<_> = selector
        .code
        .iter()
        .filter_map(|op| match op {
            Op::MakeVariant(_, tag, fields) => Some((*tag, fields.len())),
            _ => None,
        })
        .collect();
    assert_eq!(variants, [(0, 2), (0, 2), (1, 0)]);
    let slots = result["slots"].as_array().unwrap();
    let graph: Vec<_> = slots
        .iter()
        .map(|s| json!([s["owner"], s["kind"], s["reads"], s["inputs"]]))
        .collect();
    assert_eq!(
        json!(graph),
        json!([
            [0,"derived",[3],[]],
            [0,"selector",[0,1,2],[]],
            [1,"derived",[],[0,{"Param":{"owner":1,"index":0}},{"Param":{"owner":1,"index":1}}]],
            [1,"label",[],[2]],
            [1,"label",[],[2]],
            [2,"label",[],[0]],
            [0,"label",[2],[]]
        ])
    );
}

#[test]
fn selectors_export_destructured_bindings_and_capture_outer_sizes() {
    let result = report(
        r#"import glui
pub type Model { Model(strings: List(String), bits: BitArray, size: Int) }
pub fn view(m: Model) {
  let width = m.size
  glui.Column([
    case m.strings {
      ["a" as prefix <> rest, ..tail] ->
        case tail {
          [next, ..] -> glui.Text(prefix <> rest <> next)
          _ -> glui.Text(rest)
        }
      _ -> glui.Text("")
    },
    case m.bits {
      <<n:size(width), _:bits>> -> glui.Text(case n { 0 -> "zero" _ -> "more" })
      _ -> glui.Text("")
    },
  ])
}"#,
        true,
    );
    let slots = &result["slots"];
    assert_eq!(result["branches"][0]["params"], json!([3, 0]));
    assert_eq!(slots[1]["inputs"], json!([{"Param":{"owner":1,"index":2}}]));
    assert_eq!(
        slots[2]["inputs"],
        json!([
            {"Param":{"owner":1,"index":0}}, {"Param":{"owner":1,"index":1}}, {"Param":{"owner":2,"index":0}}
        ])
    );
    assert_eq!(slots[4]["reads"], json!([1, 2]));
    assert_eq!(slots[5]["inputs"], json!([{"Param":{"owner":5,"index":0}}]));
}

#[test]
fn failed_branch_rollback_keeps_siblings_and_accepts_outer_layers() {
    let result = report(
        r#"import glui
fn strict(s: String) {
  case True { True -> glui.Text(s) False -> glui.Text("") }
}
fn fail() -> String { panic }
pub fn view(m: Bool) {
  glui.Column([
    glui.Row([strict(fail())]),
    glui.Styled(case m { True -> glui.Text("") False -> glui.Text("b") }, []),
    case m { True -> glui.Text("ok") False -> glui.Decorated(glui.Text("fallback"), 1) },
  ])
}"#,
        false,
    );
    assert_eq!(result["summary"]["subtemplates"], 5);
    assert_eq!(result["branches"][0]["arms"], json!([1, 2]));
    assert_eq!(result["branches"][0]["selector"], 1);
    assert_eq!(result["branches"][1]["selector"], 2);
    assert_eq!(result["slots"][3]["owner"], 4);
    assert_eq!(result["summary"]["fragment_sites"], 2);
    assert_eq!(result["summary"]["root_fragment"], false);
}

#[test]
fn mixed_arm_inputs_respect_the_slot_limit_and_rollback_nested_subs() {
    for n in [255, 256] {
        let mut src = String::from("import glui\npub fn view(m: String) {\n");
        for i in 0..n {
            src.push_str(&format!("let s{i} = case m {{ \"\" -> \"!\" _ -> m }}\n"));
        }
        src.push_str("glui.Column([case m { x -> glui.Text(case [x,");
        for i in 0..n {
            src.push_str(&format!("s{i},"));
        }
        src.push_str("] { [head, ..] -> head _ -> \"\" }) }, glui.Text(m)]) }");
        let result = report(&src, false);
        if n == 255 {
            assert_eq!(
                result["slots"][n + 1]["inputs"].as_array().unwrap().len(),
                256
            );
            assert_eq!(result["slots"][n + 1]["owner"], 1);
        } else {
            assert_eq!(result["summary"]["subtemplates"], 1);
            assert_eq!(result["slots"][n]["kind"], "fragment");
            assert_eq!(result["slots"][n + 1]["kind"], "label");
        }
    }
}

#[test]
fn literal_record_field_ids_allow_branch_expansion_without_skipping_arguments() {
    let ui = format!("{UI}\npub fn id(n: Node, _: String) {{ n }}");
    let sdk = module("glui", &ui, vec![]);
    for (id, branches) in [("\"stable\"", 1), ("m", 0)] {
        let entry = module(
            "example",
            &format!(
                r#"import glui
pub type Item {{ Item(id: String, label: String) }}
fn render(item: Item) {{ glui.Text(item.label) |> glui.id(item.id) }}
fn checked(s) {{ case s {{ "" -> panic _ -> s }} }}
pub fn view(m: String) {{
  glui.Column([
    case m {{
      "" -> glui.Text("empty")
      _ -> render(Item({id}, checked(m)))
    }},
    glui.Text("sibling") |> glui.id("fixed"),
  ])
}}"#
            ),
            vec![("glui", "glui", &ui)],
        );
        let (_, result) = lower_modules(&[&entry, &sdk], false);
        assert_eq!(result["summary"]["branches"], branches);
        if branches == 1 {
            assert_eq!(result["slots"][1]["kind"], "derived");
            assert_eq!(result["slots"][1]["owner"], 2);
            assert_eq!(result["slots"][2]["inputs"], json!([1]));
        } else {
            assert_eq!(result["fallbacks"][0]["reason"], "dynamic_child_id");
        }
    }
}

#[test]
fn direct_root_identity_and_outer_slot_order() {
    use glui_bytecode::{AttrSource, Content, Modifier};
    let ui = format!("{UI}\npub fn id(n: Node, _: String) {{ n }}");
    let sdk = module("glui", &ui, vec![]);
    let entry = module(
        "example",
        r#"import glui
pub type Model { Model(page: String, hint: String) }
pub fn view(m: Model) {
  glui.Column([
    glui.Row([glui.Input("", "", fn(_) { 1 }, 2) |> glui.id("search")]),
    case m.page {
      "" -> glui.Text(m.hint)
      _ -> glui.Input("", m.hint, fn(_) { 1 }, 2) |> glui.id(m.hint)
    } |> glui.id("content-" <> m.page),
  ])
}"#,
        vec![("glui", "glui", &ui)],
    );
    let modules = [&entry, &sdk];
    let (template, tasks) = View::analyze(
        &entry,
        find_function(&entry, "view").unwrap(),
        false,
        &modules,
    )
    .unwrap()
    .emit(None);
    let branch = &template.subs[0].sites[3];
    assert!(matches!(
        branch.content,
        Content::Branch { selector: 2, .. }
    ));
    let opaque = &template.subs[2].sites[0];
    assert!(matches!(opaque.content, Content::Fragment { slot: 4, .. }));
    for (site, slot) in [(opaque, 5), (branch, 6)] {
        assert!(
            matches!(&site.modifiers[..], [Modifier::Attr(AttrSource::Fixed { key, value })] if key == "id" && *value == slot)
        );
    }
    assert_eq!(tasks.len(), 7);
    for (left, right, collision) in [
        ("m", "glui.id(m)", true),
        ("\"fixed\"", "glui.id(m)", true),
        ("m", "glui.id(m) |> glui.id(\"fixed\")", true),
        ("\"one\"", "glui.id(m) |> glui.id(\"fixed\")", false),
    ] {
        let source = format!(
            r#"import glui
pub fn view(m: String) {{
  glui.Column([glui.Text("left") |> glui.id({left}), glui.Text("right") |> {right}])
}}"#
        );
        let entry = module("example", &source, vec![("glui", "glui", &ui)]);
        let (_, result) = lower_modules(&[&entry, &sdk], false);
        if collision {
            assert_eq!(result["fallbacks"][0]["reason"], "dynamic_child_id");
        } else {
            assert_eq!(result["summary"]["fragments"], 0);
        }
    }
}

#[test]
fn children_arms_keep_nested_lists_scoped_and_rollback_collisions() {
    let result = report(
        r#"import glui
pub type Model { Model(name: String, other: List(glui.Node)) }
pub fn view(m: Model) {
  let tail = case m.name {
    "" -> []
    name -> {
      let title = name <> "!"
      [glui.Text(title), glui.Row([]), ..case title {
        "!" -> []
        _ -> m.other
      }]
    }
  }
  glui.Column([glui.Text("fixed"), ..tail])
}"#,
        true,
    );
    assert_eq!(result["summary"]["children_branches"], 2);
    assert_eq!(result["branches"][0]["params"], json!([0, 1]));
    assert_eq!(
        result["slots"][1]["inputs"],
        json!([{"Param":{"owner":2,"index":0}}])
    );
    let spread = result["slots"].as_array().unwrap().last().unwrap();
    assert_eq!(spread["kind"], "children");
    assert_eq!(spread["reads"], json!([1]));

    let ui = format!("{UI}\npub fn id(n: Node, _: String) {{ n }}");
    let sdk = module("glui", &ui, vec![]);
    for (outside, inside, root) in [
        ("glui.Text(m) |> glui.id(\"x\"),", "", true),
        ("", "glui.Text(m) |> glui.id(\"x\"),", false),
    ] {
        let src = format!(
            r#"import glui
pub fn view(m: String) {{
  glui.Column([glui.Text("fixed"), {outside} ..case m {{
    "" -> []
    _ -> [{inside} glui.Text("anon"), glui.Text(m) |> glui.id(m)]
  }}])
}}"#
        );
        let entry = module("example", &src, vec![("glui", "glui", &ui)]);
        let result = lower_modules(&[&entry, &sdk], false).1;
        assert_eq!(result["summary"]["root_fragment"], root);
        assert_eq!(result["summary"]["subtemplates"], 1);
        assert_eq!(
            result["slots"][0]["kind"],
            if root { "fragment" } else { "children" }
        );
    }
}

#[test]
fn only_exclusive_bound_heads_leave_the_children_branch() {
    for (subject, yes, no, factored) in [
        ("m", "[shell, glui.Text(m)]", "[shell]", true),
        ("m", "[shell, shell]", "[shell]", false),
        ("use_node(shell)", "[shell]", "[shell]", false),
        ("m", "[shell]", "[glui.Text(m)]", false),
        ("m", "[shell, ..[shell]]", "[shell]", false),
    ] {
        let result = report(
            &format!(
                r#"import glui
fn use_node(_: glui.Node) {{ "" }}
pub fn view(m: String) {{
  let shell = glui.Text(m)
  glui.Row(case {subject} {{ "" -> {yes} _ -> {no} }})
}}"#
            ),
            false,
        );
        assert_eq!(
            result["branches"][0]["site"],
            if factored { 2 } else { 1 },
            "{result}"
        );
    }
}

#[test]
fn dashboard_keeps_search_and_page_branch_with_anonymous_spreads() {
    use glui_bytecode::{AttrSource, Content, FragmentShape, Kind, Modifier, StyleSource};
    let ui = format!(
        r#"{UI}
pub fn row(nodes) {{ Row(nodes) }}
pub fn column(nodes) {{ Column(nodes) }}
pub fn text(s) {{ Text(s) }}
pub fn input(s, hint, change, submit) {{ Input(s, hint, change, submit) }}
pub fn id(n: Node, _: String) {{ n }}"#
    );
    let sdk = module("glui", &ui, vec![]);
    let entry = module(
        "example",
        r#"import gleam/int
import glui
pub type Model { Model(loading: Bool, page: Int, search: String) }
fn toolbar(m: Model) {
  let spinner = case m.loading {
    True -> [glui.text("...")]
    False -> []
  }
  glui.row([glui.input(m.search, "", fn(_) { 1 }, 2) |> glui.id("search"), ..spinner])
}
fn content(m: Model) {
  let body = case m.page {
    0 -> glui.text("home")
    6 -> glui.input("", m.search, fn(_) { 1 }, 2)
    _ -> glui.text("details")
  }
  body |> glui.id("content-" <> int.to_string(m.page)) |> glui.Styled([])
}
pub fn view(m: Model) {
  let sidebar = glui.text("sidebar")
  let overlay = case m.loading {
    True -> [glui.row([])]
    False -> []
  }
  glui.row([sidebar, glui.column([toolbar(m), content(m)]), ..overlay])
}"#,
        vec![
            ("glui", "glui", &ui),
            (
                "gleam_stdlib",
                "gleam/int",
                "pub fn to_string(_: Int) { \"\" }",
            ),
        ],
    );
    let (template, _) = View::analyze(
        &entry,
        find_function(&entry, "view").unwrap(),
        false,
        &[&entry, &sdk],
    )
    .unwrap()
    .emit(None);
    let sites = &template.subs[0].sites;
    assert!(matches!(
        sites[0].content,
        Content::Element {
            kind: Kind::Row,
            ..
        }
    ));
    assert!(sites.iter().any(|s| matches!(s.content, Content::Element { kind: Kind::Input, .. })
        && matches!(&s.modifiers[..], [Modifier::Attr(AttrSource::Static { key, value })] if key == "id" && value == "search")));
    assert_eq!(
        sites
            .iter()
            .filter(|s| matches!(
                s.content,
                Content::Branch {
                    shape: FragmentShape::Children,
                    ..
                }
            ))
            .count(),
        2
    );
    assert!(sites.iter().any(|s| matches!(&s.content, Content::Branch { arms, .. } if arms.len() == 3)
        && matches!(&s.modifiers[..], [Modifier::Attr(AttrSource::Fixed { key, .. }), Modifier::Style(StyleSource::Static(_))] if key == "id")));
    assert!(matches!(
        template.subs[4].sites[0].content,
        Content::Fragment {
            shape: FragmentShape::Node,
            ..
        }
    ));
}

#[test]
fn strict_nodes_finish_in_definition_order_before_use_site_work() {
    for (children, branches) in [
        ("a, b", 2),
        ("b, a", 0),
        ("glui.Text(fail()), a, b", 0),
        ("a, glui.Text(fail()), b", 0),
        ("glui.Styled(a, [number()]), b", 0),
    ] {
        let result = report(
            &format!(
                r#"import glui
fn fail() -> String {{ panic }}
fn number() -> Int {{ panic }}
pub fn view(m: Bool) {{
  let first = case m {{ True -> glui.Text(fail()) False -> glui.Text("") }}
  let a = glui.Styled(first, [number()])
  let b = case m {{ True -> glui.Text("") False -> glui.Text(fail()) }}
  glui.Row([{children}])
}}"#
            ),
            false,
        );
        assert_eq!(result["summary"]["branches"], branches, "{children}");
        assert_eq!(
            result["summary"]["root_fragment"],
            branches == 0,
            "{children}"
        );
    }
}

#[test]
fn rolled_back_strict_child_replays_once_without_leaking_arm_tasks() {
    let ui = format!("{UI}\npub fn id(n: Node, _: String) {{ n }}");
    let sdk = module("glui", &ui, vec![]);
    let entry = module(
        "example",
        r#"import glui
fn fail() -> String { panic }
pub fn view(m: String) {
  let body = case m { "" -> glui.Text(fail()) _ -> glui.Text(m) }
  glui.Column([
    glui.Row([body |> glui.id(m), glui.Text("") |> glui.id("fixed")]),
    case m { "" -> glui.Text("empty") _ -> glui.Text(m) },
  ])
}"#,
        vec![("glui", "glui", &ui)],
    );
    let result = lower_modules(&[&entry, &sdk], false).1;
    assert_eq!(result["summary"]["root_fragment"], false);
    assert_eq!(result["fallbacks"][0]["reason"], "dynamic_child_id");
    assert_eq!(result["branches"][0]["selector"], 1);
    assert_eq!(result["branches"][0]["arms"], json!([1, 2]));
    assert_eq!(result["summary"]["slots"], 3);
}

#[test]
fn spreads_and_opaque_siblings_only_group_possible_id_collisions() {
    let ui = format!("{UI}\npub fn id(n: Node, _: String) {{ n }}");
    let sdk = module("glui", &ui, vec![]);
    for (left, rest, collision) in [
        ("\"x\"", "..[glui.Text(m.r) |> glui.id(m.r)]", true),
        ("\"x\"", "..[glui.Text(m.r) |> glui.id(\"x\")]", false),
        ("m.l", "..[glui.Text(m.r) |> glui.id(\"x\")]", true),
        ("m.l", "m.render(m.r)", true),
        ("m.l", "..recur(m.r)", true),
        ("m.l", "..wrap([glui.Text(m.r)])", false),
        ("m.l", "..wrap([glui.Text(m.r) |> glui.id(m.r)])", true),
    ] {
        let source = format!(
            r#"import glui
pub type Model {{ Model(l: String, r: String, render: fn(String) -> glui.Node) }}
fn wrap(xs: List(glui.Node)) {{ let ys = xs
  ys }}
fn recur(s: String) -> List(glui.Node) {{
  case s {{ "" -> [] _ -> recur("") }}
}}
pub fn view(m: Model) {{
  glui.Column([glui.Text(m.l) |> glui.id({left}), {rest}])
}}"#
        );
        let entry = module("example", &source, vec![("glui", "glui", &ui)]);
        let (_, result) = lower_modules(&[&entry, &sdk], false);
        assert_eq!(result["summary"]["root_fragment"], collision, "{source}");
        if collision {
            assert_eq!(result["fallbacks"][0]["reason"], "dynamic_child_id");
        }
    }
}

#[test]
fn mapped_tail_tracks_callback_results_and_effective_attributes() {
    let ui = format!(
        r#"{UI}
pub fn id(n: Node, _: String) {{ n }}
pub fn attr(n: Node, _: String, _: String) {{ n }}"#
    );
    let list = r#"
pub fn map(_: List(a), _: fn(a) -> b) -> List(b) { [] }
pub fn filter_map(_: List(a), _: fn(a) -> Result(b, e)) -> List(b) { [] }
"#;
    for (operation, collision) in [
        ("list.map(render)", false),
        (
            r#"list.map(fn(s) { glui.Text(s) |> glui.attr("label", s) })"#,
            false,
        ),
        (
            r#"list.map(fn(s) { glui.Text(s) |> glui.attr("id", s) })"#,
            true,
        ),
        (
            r#"list.map(fn(s) { glui.Text(s) |> glui.attr(s, s) })"#,
            true,
        ),
        (
            r#"list.filter_map(fn(s) { case s { "" -> Error(Nil) _ -> Ok(render(s)) } })"#,
            false,
        ),
        (
            r#"list.filter_map(fn(s) { Ok(glui.Text(s) |> glui.id(s)) })"#,
            true,
        ),
    ] {
        let source = format!(
            r#"import gleam/list
import glui
fn render(s) {{ glui.Text(s) }}
pub fn view(m: String) {{
  let tail = [m] |> {operation}
  glui.Column([glui.Text("fixed") |> glui.id("x"), ..tail])
}}"#
        );
        let entry = module(
            "example",
            &source,
            vec![("glui", "glui", &ui), ("gleam_stdlib", "gleam/list", list)],
        );
        let (template, _) = View::analyze(
            &entry,
            find_function(&entry, "view").unwrap(),
            false,
            &[&entry],
        )
        .unwrap()
        .emit(None);
        assert_eq!(
            matches!(
                template.subs[0].sites[0].content,
                glui_bytecode::Content::Fragment { .. }
            ),
            collision,
            "{source}"
        );
    }
}

#[test]
fn dynamic_arm_identity_groups_the_siblings_in_one_fragment() {
    let ui = format!("{UI}\npub fn id(n: Node, _: String) {{ n }}");
    let entry = module(
        "example",
        r#"import glui
pub fn view(m: String) {
  glui.Column([
    case m {
      "" -> glui.Text("a")
      id -> glui.Text("b") |> glui.id(id)
    },
    glui.Text("c") |> glui.id("fixed"),
  ])
}"#,
        vec![("glui", "glui", &ui)],
    );
    let sdk = module("glui", &ui, vec![]);
    let (_, result) = lower_modules(&[&entry, &sdk], false);
    assert_eq!(result["fallbacks"][0]["reason"], "dynamic_child_id");
    assert_eq!(result["summary"]["subtemplates"], 1);
    assert_eq!(result["summary"]["slots"], 1);
}

#[test]
fn fan_in_limit_falls_back_without_partial_tasks() {
    for n in [256, 257] {
        let mut src = String::from("import glui\npub fn view(m: String) {\n");
        for i in 0..n {
            src.push_str(&format!("let s{i} = case m {{ \"\" -> \"!\" _ -> m }}\n"));
        }
        src.push_str("glui.Column([glui.Text(case [");
        for i in 0..n {
            src.push_str(&format!("s{i},"));
        }
        src.push_str("] { [x, ..] -> x _ -> \"\" })]) }");
        let result = report(&src, false);
        if n == 256 {
            assert_eq!(result["slots"][n]["inputs"].as_array().unwrap().len(), n);
        } else {
            assert_eq!(result["summary"]["slots"], 1);
            assert_eq!(result["summary"]["root_fragment"], true);
        }
    }
}

#[test]
fn lexical_labels_read_only_their_own_model_fields() {
    for prefix in [
        "let count = model.count\n let name = model.name",
        "let Model(count:, name:) = model",
        "let alias = model\n let Model(name:, count:) = alias",
    ] {
        let result = report(
            &format!(
                r#"import glui
import gleam/int
pub type Model {{ Model(count: Int, name: String) }}
pub fn view(model: Model) {{
  {prefix}
  glui.Column([glui.Text("Fixed"), glui.Text(int.to_string(count)), glui.Text(name)])
}}"#
            ),
            true,
        );
        assert_eq!(result["summary"]["fragments"], 0, "{prefix}");
        assert_eq!(result["summary"]["slots"], 2);
        assert_eq!(result["slots"][0]["site"], 2);
        assert_eq!(result["slots"][0]["reads"], json!([0]));
        assert_eq!(result["slots"][1]["site"], 3);
        assert_eq!(result["slots"][1]["reads"], json!([1]));
    }
}

#[test]
fn single_use_nodes_retain_their_definition_scope() {
    let result = report(
        r#"import glui
pub type Model { Model(count: Int, name: String) }
pub fn view(model: Model) {
  let x = model.count
  let x = model.name
  let leaf = glui.Text(x)
  let x = "fixed"
  glui.Column([glui.Text(x), leaf, {
    let alias = model
    let n = alias.count
    glui.Input(x, x, fn(_) { n }, n)
  }])
}"#,
        true,
    );
    assert_eq!(result["summary"]["fragments"], 0);
    assert_eq!(result["slots"][0]["site"], 2);
    assert_eq!(result["slots"][0]["reads"], json!([1]));
    assert_eq!(result["slots"][1]["reads"], json!([0]));
    for i in [2, 3] {
        assert_eq!(result["slots"][i]["inputs"], json!([1]));
        assert_eq!(result["slots"][i]["reads"], json!([]));
    }
}

#[test]
fn nested_fragments_keep_free_variables_in_guards_and_assert_messages() {
    let result = report(
        r#"import glui
pub fn view(model: #(Int, String)) {
  let #(count, name) = model
  glui.Column([
    { let assert True = count == 0 as name
      glui.Text("zero") },
    case 0 { n if n == count -> glui.Text("zero") _ -> glui.Text("") },
    { let leaf = glui.Text(name)
      leaf },
  ])
}"#,
        true,
    );
    assert_eq!(result["summary"]["fragments"], 1);
    assert_eq!(result["slots"][1]["kind"], "selector");
    assert_eq!(result["slots"][0]["reads"], json!([0, 1]));
    assert_eq!(result["slots"][1]["reads"], json!([0]));
    assert_eq!(result["slots"][2]["reads"], json!([1]));
}

#[test]
fn static_utility_lets_become_template_styles() {
    let style = r#"pub type Style { Padding(Int) Gap(Int) }
pub fn gap(n) { Gap(n * 4) }
pub fn p(n) { Padding(n * 4) }"#;
    let sdk = module("glui/style", style, vec![]);
    let entry = module(
        "example",
        r#"import glui
import glui/style as s
pub fn view(_) {
  let units = 2
  let box_style = [s.gap(units), s.p(4)]
  glui.Column([]) |> glui.style(box_style)
}"#,
        vec![
            ("glui", "glui/style", style),
            (
                "glui",
                "glui",
                r#"import glui/style
pub type Node { Column(List(Node)) Styled(Node, List(style.Style)) }
pub fn style(node, styles) { Styled(node, styles) }"#,
            ),
        ],
    );
    let view = find_function(&entry, "view").unwrap();
    let (template, slots) = View::analyze(&entry, view, false, &[&entry, &sdk])
        .unwrap()
        .emit(None);
    assert!(slots.is_empty());
    let mut expected = glui_bytecode::Style::default();
    expected
        .legacy(glui_bytecode::Utility::Gap, 8, Default::default())
        .unwrap();
    expected
        .legacy(glui_bytecode::Utility::Padding, 16, Default::default())
        .unwrap();
    assert_eq!(template.styles, vec![expected]);
}

#[test]
fn style_slots_follow_children_and_keep_static_runs_in_place() {
    use glui_bytecode::{AttrSource, Content, Modifier, Style, StyleSource, Utility};
    let style = "pub type Style { Padding(Int) Gap(Int) }";
    let ui = r#"import glui/style
pub type Node { Column(List(Node)) Text(String) Styled(Node, List(style.Style)) Decorated(Node, Attribute) }
pub type Attribute { Attribute(String, String) }
pub fn style(node, styles) { Styled(node, styles) }
pub fn attr(node, key, value) { Decorated(node, Attribute(key, value)) }"#;
    let entry = module(
        "example",
        r#"import glui
import glui/style as s
pub type Model { Model(a: List(s.Style), b: List(s.Style), text: String) }
pub fn view(m: Model) {
  glui.Column([glui.Text(m.text) |> glui.style(m.b)])
  |> glui.style([s.Gap(1)])
  |> glui.style(m.a)
  |> glui.style([s.Gap(2)])
  |> glui.style([s.Padding(3)])
  |> glui.attr("label", m.text)
  |> glui.style(m.b)
}"#,
        vec![("glui", "glui/style", style), ("glui", "glui", ui)],
    );
    let sdk = module("glui/style", style, vec![]);
    let modules = [&entry, &sdk];
    let view = find_function(&entry, "view").unwrap();
    let mut report = Report::default();
    let (template, tasks) = View::analyze(&entry, view, false, &modules)
        .unwrap()
        .emit(Some(&mut report));
    let (_, slots) = emit_jobs(
        Worklist::new(&modules),
        view,
        &tasks,
        Projection::Total,
        &mut &entry,
        Some(&mut report),
    )
    .unwrap();
    let Content::Element { style, .. } = &template.subs[0].sites[0].content else {
        panic!("expected a static column")
    };
    let mut expected = Style::default();
    expected
        .legacy(Utility::Gap, 1, Default::default())
        .unwrap();
    assert_eq!(template.styles[*style], expected);
    let dynamic = |slot| Modifier::Style(StyleSource::Dynamic(slot));
    assert_eq!(
        &template.subs[0].sites[0].modifiers,
        &[
            dynamic(2),
            Modifier::Style(StyleSource::Static(1)),
            Modifier::Attr(AttrSource::Fixed {
                key: "label".into(),
                value: 3
            }),
            dynamic(4),
        ]
    );
    expected
        .legacy(Utility::Gap, 2, Default::default())
        .unwrap();
    expected
        .legacy(Utility::Padding, 3, Default::default())
        .unwrap();
    assert_eq!(template.styles[1], expected);
    assert!(matches!(&template.subs[0].sites[1].content,
        Content::Element { binding: Some(0), .. } if template.subs[0].sites[1].modifiers == [dynamic(1)]));
    let result = report.json(&entry, &template, &slots);
    assert_eq!(result["summary"]["dynamic_style_slots"], 3);
    for (i, field) in [2, 1, 0, 2, 1].into_iter().enumerate() {
        assert_eq!(result["slots"][i]["reads"], json!([field]));
    }
}

#[test]
fn only_total_style_helpers_can_move_past_toolbar_tasks() {
    let style = r#"pub type Style { Property(String, Int) Padding(Int) }
 fn value(key, n) { Property(key, n) }
 pub fn rotate(n) { value("rotate", n) }
 pub fn p(units) { Padding(units * 4) }"#;
    let ui = r#"import glui/style
 pub type Node { Column(List(Node)) Row(List(Node)) Text(String) Styled(Node, List(style.Style)) }
 pub fn row(nodes) { Row(nodes) }
 pub fn style(node, styles) { Styled(node, styles) }"#;
    let sdk = module("glui/style", style, vec![]);
    let widgets = module("glui", ui, vec![("glui", "glui/style", style)]);
    let compile = |binding: &str| {
        let entry = module(
            "example",
            &format!(
                r#"import glui
 import glui/style as s
 pub type Model {{ Model(live: Bool, angle: Int, label: String, units: Int) }}
 pub fn view(m: Model) {{
   let spinner = {binding}
   glui.Column([glui.Text(m.label), ..spinner])
 }}"#
            ),
            vec![("glui", "glui/style", style), ("glui", "glui", ui)],
        );
        lower_modules(&[&entry, &widgets, &sdk], true).1
    };
    let result = compile(
        "case m.live { True -> [glui.row([]) |> glui.style([s.rotate(m.angle)])] False -> [] }",
    );
    assert_eq!(result["summary"]["root_fragment"], false);
    assert_eq!(result["summary"]["children_branches"], 1);
    assert_eq!(result["slots"][1]["kind"], "selector");
    assert_eq!(result["slots"][1]["reads"], json!([0]));
    assert_eq!(result["slots"][2]["reads"], json!([1]));

    let bad = compile("[glui.row([]) |> glui.style([s.p(m.units)])]");
    assert_eq!(bad["summary"]["root_fragment"], true);
    assert_eq!(bad["fallbacks"][0]["reason"], "scoped_view");
}

#[test]
fn child_trap_precedes_parent_style_trap() {
    let result = report(
        r#"import glui
pub fn view(_) {
  glui.Column([glui.Text(panic as "child first")])
  |> glui.Styled(panic as "style second")
}"#,
        true,
    );
    assert_eq!(result["slots"][0]["kind"], "label");
    assert_eq!(result["slots"][1]["kind"], "style");
}

#[test]
fn imported_style_layers_follow_the_inner_to_outer_order() {
    let style = r#"pub type Style { Padding(Int) Gap(Int) }
pub fn gap(n) { Gap(n * 4) }"#;
    let ui = r#"import glui/style
pub type Node { Column(List(Node)) Styled(Node, List(style.Style)) }"#;
    let wrappers = r#"import glui
import glui/style as s
fn space(n) { [s.gap(n)] }
pub fn column(children) {
  let items = children
  glui.Styled(glui.Column(items), space(2))
}
pub fn segmented(node) { glui.Styled(node, space(3)) }"#;
    let styles = module("glui/style", style, vec![]);
    let deps = vec![("glui", "glui/style", style), ("glui", "glui", ui)];
    let sdk = module("glui/components", wrappers, deps.clone());
    let mut deps = deps;
    deps.push(("glui", "glui/components", wrappers));
    let entry = module(
        "example",
        r#"import glui
import glui/style as s
import glui/components as c
pub fn view(_) {
  let n = 7
  c.column([]) |> c.segmented |> glui.Styled([s.gap(n)])
}"#,
        deps,
    );
    let view = find_function(&entry, "view").unwrap();
    let (template, slots) = View::analyze(&entry, view, false, &[&entry, &styles, &sdk])
        .unwrap()
        .emit(None);
    assert!(slots.is_empty());
    let mut expected = glui_bytecode::Style::default();
    for gap in [8, 12, 28] {
        expected
            .legacy(glui_bytecode::Utility::Gap, gap, Default::default())
            .unwrap();
    }
    assert_eq!(template.styles, vec![expected]);
}

#[test]
fn wrappers_preserve_caller_scope_and_independent_sites() {
    let result = report(
        r#"import glui
pub type Model { Model(a: String, b: String, save: Int, cancel: Int) }
fn action(label, msg) { glui.OnClick(glui.Button(label), msg) }
fn inner(x, y) {
  let label = x
  glui.Column([glui.Text(label), glui.Text(y), glui.Text(x <> y)])
}
fn wrap(x, y) { inner(x, y) }
pub fn view(model: Model) {
  let x = model.a
  glui.Column([wrap(model.b, x), action("Same", model.save), action("Same", model.cancel)])
}"#,
        true,
    );
    assert_eq!(result["summary"]["static_elements"], 7);
    assert_eq!(
        result["slots"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| json!([s["site"], s["kind"], s["reads"]]))
            .collect::<Vec<_>>(),
        [
            json!([2, "label", [1]]),
            json!([3, "label", [0]]),
            json!([4, "label", [0, 1]]),
            json!([5, "click", [2]]),
            json!([6, "click", [3]])
        ]
    );
}

#[test]
fn imported_layout_keeps_private_helpers_and_localizes_unsupported_children() {
    let components = r#"import glui
fn private_label(s) { s <> "!" }
pub fn text(s) { glui.Text(private_label(s)) }
pub fn heading(s) { glui.Decorated(glui.Text(s), 1) }
pub fn column(children) { glui.Column(children) }
pub fn row(children) { glui.Row(children) }
pub fn segmented(node) { glui.Styled(node, []) }"#;
    let sdk = module("glui/components", components, vec![("glui", "glui", UI)]);
    let entry = module(
        "example",
        r#"import glui/components as c
pub type Model { Model(a: String, b: String) }
pub fn view(model: Model) {
  c.column([c.heading("T"), c.row([c.text(model.b)]) |> c.segmented])
}"#,
        vec![
            ("glui", "glui", UI),
            ("glui", "glui/components", components),
        ],
    );
    let modules = [&entry, &sdk];
    let view = find_function(&entry, "view").unwrap();
    let mut report = Report::default();
    let (template, tasks) = View::analyze(&entry, view, false, &modules)
        .unwrap()
        .emit(Some(&mut report));
    let (_, slots) = emit_jobs(
        Worklist::new(&modules),
        view,
        &tasks,
        Projection::Total,
        &mut &entry,
        Some(&mut report),
    )
    .unwrap();
    let result = report.json(&entry, &template, &slots);
    assert_eq!(result["summary"]["static_elements"], 3);
    assert_eq!(result["summary"]["fragments"], 1);
    assert_eq!(result["fallbacks"][0]["callee"], "glui/components.heading");
    assert_eq!(result["fallbacks"][0]["parent"], 0);
    assert_eq!(result["slots"][1]["reads"], json!([1]));
    assert!(
        result["slots"][1]["source"]
            .as_str()
            .unwrap()
            .starts_with("glui/components.gleam:")
    );
}

#[test]
fn static_attributes_and_fixed_handlers_preserve_order_and_reads() {
    use glui_bytecode::{AttrSource, Content, HandlerSource, Modifier};

    let ui = r#"
pub type Attribute { Attribute(String, String) }
pub type Node {
  Column(List(Node))
  Button(String)
  Text(String)
  OnClick(Node, Int)
  Decorated(Node, Attribute)
  Handle(Node, String, Bool, fn(String) -> #(Int, Bool))
}
pub fn attr(n, k, v) { Decorated(n, Attribute(k, v)) }
pub fn role(n, s) { attr(n, "role", s) }
pub fn id(n, s) { attr(n, "id", s) }
pub fn label(n, s) { attr(n, "label", s) }
pub fn disabled(n, b) { attr(n, "disabled", case b { True -> "true" False -> "false" }) }
pub fn prevent_close(n, b) { attr(n, "prevent_close", case b { True -> "true" False -> "false" }) }
pub fn a11y_live(n, s) { attr(n, "a11y_live", s) }
pub fn listen(n, event, capture, cb) { Handle(n, event, capture, cb) }
pub fn on(n, event, cb) { listen(n, event, False, fn(data) { #(cb(data), False) }) }
"#;
    let components = r#"import glui
import gleam/int
pub fn heading(s, level) {
  glui.Text(s) |> glui.role("heading") |> glui.attr("a11y_level", int.to_string(level)) |> glui.label(s)
}"#;
    let deps = vec![
        ("glui", "glui", ui),
        (
            "gleam_stdlib",
            "gleam/int",
            "pub fn to_string(_: Int) { \"\" }",
        ),
    ];
    let sdk = module("glui", ui, vec![]);
    let widgets = module("glui/components", components, deps.clone());
    let mut deps = deps;
    deps.push(("glui", "glui/components", components));
    let entry = module(
        "example",
        r#"import glui
import glui/components as c
pub type Model { Model(text: String, action: Int, other: Int) }
fn factory(m: Model) { fn(_) { m.other } }
pub fn view(m: Model) {
  glui.Column([
    c.heading("Title", 1),
    glui.Button("off") |> glui.disabled(True),
    glui.Button(m.text) |> glui.OnClick(m.action) |> glui.listen("down", True, fn(_) { #(m.other, True) }),
    glui.Button("b") |> glui.Handle("down", False, fn(_) { #(m.other, False) }) |> glui.OnClick(m.action),
    glui.Button("c") |> glui.id("search") |> glui.on("click", factory(m)),
  ]) |> glui.Decorated(glui.Attribute("role", "main")) |> glui.listen("up", False, fn(_) { #(m.action, False) })
}"#,
        deps,
    );
    let modules = [&entry, &widgets, &sdk];
    let view = find_function(&entry, "view").unwrap();
    let mut report = Report::default();
    let (template, tasks) = View::analyze(&entry, view, false, &modules)
        .unwrap()
        .emit(Some(&mut report));
    let modifiers = |i: usize| template.subs[0].sites[i].modifiers.as_slice();
    let attr = |k: &str, v: &str| {
        Modifier::Attr(AttrSource::Static {
            key: k.into(),
            value: v.into(),
        })
    };
    let handler = |name: &str, capture, callback| {
        Modifier::Handler(HandlerSource::Fixed {
            name: name.into(),
            capture,
            callback,
        })
    };
    assert_eq!(
        modifiers(0),
        [attr("role", "main"), handler("up", false, 6)]
    );
    assert_eq!(
        modifiers(1),
        [
            attr("role", "heading"),
            attr("a11y_level", "1"),
            attr("label", "Title")
        ]
    );
    assert_eq!(modifiers(2), [attr("disabled", "true")]);
    assert_eq!(modifiers(3), [handler("down", true, 2)]);
    assert_eq!(modifiers(4), [handler("down", false, 3)]);
    assert_eq!(
        modifiers(5),
        [attr("id", "search"), handler("click", false, 5)]
    );
    let (_, slots) = emit_jobs(
        Worklist::new(&modules),
        view,
        &tasks,
        Projection::Total,
        &mut &entry,
        Some(&mut report),
    )
    .unwrap();
    let result = report.json(&entry, &template, &slots);
    let order: Vec<_> = result["slots"]
        .as_array()
        .unwrap()
        .iter()
        .map(|slot| json!([slot["kind"], slot["reads"]]))
        .collect();
    assert_eq!(
        json!(order),
        json!([
            ["label", [0]],
            ["click", [1]],
            ["handler", [2]],
            ["handler", [2]],
            ["click", [1]],
            ["handler", [2]],
            ["handler", [1]]
        ])
    );

    let dynamic = module(
        "example",
        r#"import glui
pub type Model {
  Model(busy: Bool, title: String, dirty: Bool, live: String, event: String, cap: Bool, doc_id: String, arbitrary_key: String)
}
pub fn view(m: Model) {
  let key = case m.busy { True -> "disabled" False -> "selected" }
  glui.Column([
    glui.Text("a") |> glui.disabled(m.busy) |> glui.label(m.title)
      |> glui.prevent_close(m.dirty) |> glui.a11y_live(m.live),
    glui.Text("b") |> glui.attr(key, "true"),
    glui.Text("c") |> glui.listen(m.event, m.cap, fn(_) { #(1, False) }),
    glui.Text("d") |> glui.on(m.event, fn(_) { 1 }),
    glui.Column([glui.Text("e") |> glui.id(m.doc_id)]),
    glui.Column([glui.Text("f") |> glui.attr(m.arbitrary_key, "x")]),
    glui.Column([glui.Text("g") |> glui.Decorated(glui.Attribute(m.arbitrary_key, m.title))
      |> glui.id(m.doc_id) |> glui.id("stable")]),
    glui.Column([glui.Text("h") |> glui.id("inner") |> glui.attr(case m.busy { True -> "id" False -> "label" }, m.title)]),
  ])
}"#,
        vec![("glui", "glui", ui)],
    );
    let modules = [&dynamic, &sdk];
    let view = find_function(&dynamic, "view").unwrap();
    let mut report = Report::default();
    let (template, tasks) = View::analyze(&dynamic, view, false, &modules)
        .unwrap()
        .emit(Some(&mut report));
    let (_, slots) = emit_jobs(
        Worklist::new(&modules),
        view,
        &tasks,
        Projection::Total,
        &mut &dynamic,
        Some(&mut report),
    )
    .unwrap();
    let result = report.json(&dynamic, &template, &slots);
    let modifiers = |i: usize| template.subs[0].sites[i].modifiers.as_slice();
    for (i, key) in ["disabled", "label", "prevent_close", "a11y_live"]
        .iter()
        .enumerate()
    {
        assert_eq!(
            modifiers(1)[i],
            Modifier::Attr(AttrSource::Fixed {
                key: (*key).into(),
                value: i + 1
            })
        );
        assert_eq!(result["slots"][i + 1]["reads"], json!([i]));
    }
    assert_eq!(slots[0].kind, SlotKind::Derived);
    assert_eq!(slots[0].reads.as_deref(), Some(&[0][..]));
    assert_eq!(modifiers(2), [Modifier::Attr(AttrSource::Dynamic(5))]);
    assert_eq!(slots[5].inputs, [glui_bytecode::SlotInput::Derived(0)]);
    assert_eq!(slots[5].reads.as_deref(), Some(&[][..]));
    for (site, slot) in [(3, 6), (4, 7)] {
        assert_eq!(
            modifiers(site),
            [Modifier::Handler(HandlerSource::Dynamic(slot))]
        );
    }
    assert_eq!(result["slots"][6]["reads"], json!([4, 5]));
    assert_eq!(result["slots"][7]["reads"], json!([4]));
    for site in [6, 8, 12] {
        assert!(matches!(
            template.subs[0].sites[site].content,
            Content::Element { .. }
        ));
    }
    assert!(matches!(
        modifiers(10),
        [
            Modifier::Attr(AttrSource::Dynamic(_)),
            Modifier::Attr(AttrSource::Fixed { .. }),
            Modifier::Attr(AttrSource::Static { .. })
        ]
    ));
    assert_eq!(result["slots"][10]["reads"], json!([1, 7]));
    assert_eq!(result["summary"]["dynamic_attr_slots"], 10);
    assert_eq!(result["summary"]["handler_slots"], 2);
}

#[test]
fn ordered_tasks_bind_base_arguments_before_modifiers() {
    use glui_bytecode::Content;

    let entry = example(
        r#"import glui
pub type Model { Model(value: String, change: Int, submit: Int, label: String, action: Int) }
pub fn view(m: Model) {
  glui.Column([
    glui.Row([glui.Input(m.value, "hint", fn(_) { m.change }, m.submit)]),
    glui.Button(m.label) |> glui.OnClick(m.action),
  ])
}"#,
    );
    let view = find_function(&entry, "view").unwrap();
    let mut report = Report::default();
    let (template, tasks) = View::analyze(&entry, view, false, &[&entry])
        .unwrap()
        .emit(Some(&mut report));
    assert!(matches!(
        template.subs[0].sites[2].content,
        Content::Element {
            binding: Some(0),
            input: Some(1),
            click: Some(2),
            ..
        }
    ));
    assert!(matches!(
        template.subs[0].sites[3].content,
        Content::Element {
            binding: Some(3),
            click: Some(4),
            ..
        }
    ));
    let (_, slots) = emit_jobs(
        Worklist::new(&[&entry]),
        view,
        &tasks,
        Projection::Total,
        &mut &entry,
        Some(&mut report),
    )
    .unwrap();
    let result = report.json(&entry, &template, &slots);
    for (id, (site, kind)) in [
        (2, "label"),
        (2, "input"),
        (2, "click"),
        (3, "label"),
        (3, "click"),
    ]
    .into_iter()
    .enumerate()
    {
        let slot = &result["slots"][id];
        assert_eq!(slot["site"], site);
        assert_eq!(slot["kind"], kind);
        assert_eq!(slot["reads"], json!([id]));
        assert_eq!(slot["slot_kind"], "binding");
        assert_eq!(slot["inputs"], json!([]));
    }
}

#[test]
fn lowering_and_reports_follow_tasks_not_site_preorder() {
    let entry = example(
        r#"import glui
pub type Model { Model(name: String) }
fn capture(m: Model) { fn() { m } }
pub fn view(m: Model) {
  glui.Column([glui.Text(m.name), glui.Decorated(glui.Text(capture(m)().name), 1)])
}"#,
    );
    let view = find_function(&entry, "view").unwrap();
    let (mut template, mut tasks) = View::analyze(&entry, view, false, &[&entry])
        .unwrap()
        .emit(None);
    // Exchange sibling sites without moving their computations to exercise
    // a non-monotonic execution schedule.
    template.subs[0].sites.swap(1, 2);
    tasks[0].site = 2;
    tasks[1].site = 1;
    let mut report = Report::default();
    report.bind(&tasks);
    let (_, slots) = emit_jobs(
        Worklist::new(&[&entry]),
        view,
        &tasks,
        Projection::Total,
        &mut &entry,
        Some(&mut report),
    )
    .unwrap();
    let result = report.json(&entry, &template, &slots);
    let label = &result["slots"][0];
    assert_eq!(label["site"], 2);
    assert_eq!(label["kind"], "label");
    assert_eq!(label["reads"], json!([0]));
    assert!(label["whole_model_reason"].is_null());
    let fragment = &result["slots"][1];
    assert_eq!(fragment["site"], 1);
    assert_eq!(fragment["kind"], "fragment");
    assert!(fragment["reads"].is_null());
    assert_eq!(fragment["fallback_reason"], "modifier_unsupported");
    assert_eq!(fragment["whole_model_reason"], "model_arg");
    assert_eq!(
        fragment["whole_model_detail"],
        json!({"function":"example.capture", "reason":"closure_capture"})
    );
    assert_eq!(result["fallbacks"][0]["slot"], 1);
    assert_eq!(result["fallbacks"][0]["site"], 1);
}

#[test]
fn failed_nested_expansion_discards_tasks_fallbacks_and_strict_uses() {
    let result = report(
        r#"import glui
pub type Model { Model(first: String, second: String, last: String) }
fn strict(s) { s <> "!" }
fn bad(x, y) {
  glui.Column([glui.Text(x), glui.Decorated(y, 1), y])
}
fn outer(x, y) { glui.Row([bad(x, glui.Text(strict(y))), glui.Text(y)]) }
pub fn view(m: Model) {
  glui.Column([glui.Text(m.first), outer(strict(m.second), m.last), glui.Text(m.first)])
}"#,
        true,
    );
    assert_eq!(result["summary"]["sites"], 6);
    assert_eq!(result["summary"]["slots"], 4);
    let [fallback] = result["fallbacks"].as_array().unwrap().as_slice() else {
        panic!("only the failed inner call should be a fragment")
    };
    assert_eq!(fallback["callee"], "example.bad");
    assert_eq!(fallback["parent"], 2);
    assert_eq!(fallback["slot"], 1);
    assert_eq!(fallback["site"], 3);
    for (id, (site, reads)) in [
        (1, json!([0])),
        (3, json!([1, 2])),
        (4, json!([2])),
        (5, json!([0])),
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(result["slots"][id]["site"], site);
        assert_eq!(result["slots"][id]["reads"], reads);
    }
}

#[test]
fn unsafe_calls_roll_back_every_speculative_child() {
    for call in [
        "direct()",
        "left()",
        "reverse(fail(), fail())",
        "unused(fail())",
        "repeat(glui.Text(fail()))",
        "after(fail())",
        "glui.OnClick(action(1), 2)",
    ] {
        let result = report(
            &format!(
                r#"import glui
fn direct() -> glui.Node {{ glui.Column([direct()]) }}
fn left() -> glui.Node {{ right() }}
fn right() -> glui.Node {{ left() }}
fn fail() -> String {{ panic }}
fn reverse(a,b) {{ glui.Row([glui.Text(b), glui.Text(a)]) }}
fn unused(a) {{ glui.Column([]) }}
fn duplicate(a) {{ glui.Column([glui.Text(a), glui.Text(a)]) }}
fn repeat(n) {{ glui.Column([n, n]) }}
fn after(a) {{ glui.Column([glui.Text(fail()), glui.Text(a)]) }}
fn action(msg) {{ glui.OnClick(glui.Button("go"), msg) }}
pub fn view(m: String) {{ glui.Column([{call}, glui.Text(m)]) }}"#
            ),
            true,
        );
        assert_eq!(result["summary"]["sites"], 3, "{call}");
        assert_eq!(result["summary"]["fragments"], 1, "{call}");
        assert_eq!(result["slots"][0]["kind"], "fragment", "{call}");
        assert_eq!(result["slots"][1]["site"], 2);
    }
}

#[test]
fn expansion_limits_keep_a_single_call_site_fragment() {
    for fanout in [1, 4] {
        let depth = if fanout == 1 { 9 } else { 8 };
        let mut src = String::from("import glui\nfn w0() { glui.Column([]) }\n");
        for i in 1..depth {
            let call = format!("w{}()", i - 1);
            let body = if fanout == 1 {
                call
            } else {
                format!("glui.Column([{}])", vec![call; fanout].join(","))
            };
            src.push_str(&format!("fn w{i}() {{ {body} }}\n"));
        }
        src.push_str(&format!("pub fn view(_) {{ w{}() }}", depth - 1));
        let result = report(&src, true);
        assert_eq!(result["summary"]["sites"], 1);
        assert_eq!(result["summary"]["root_fragment"], true);
    }
}

#[test]
fn unsafe_prefixes_keep_the_whole_body() {
    for prefix in [
        "let assert True = model.a == 0",
        "helper(model)",
        "let first = glui.Text(helper(model))\n let second = glui.Text(helper(model))",
    ] {
        let children = if prefix.starts_with("let first") {
            "second, first"
        } else {
            ""
        };
        let result = report(
            &format!(
                r#"import glui
pub type Model {{ Model(a: Int, b: Int) }}
fn helper(_) {{ "label" }}
pub fn view(model: Model) {{
  {prefix}
  glui.Column([{children}])
}}"#
            ),
            true,
        );
        assert_eq!(result["fallbacks"][0]["reason"], "scoped_view", "{prefix}");
    }
}

#[test]
fn child_ranges_keep_fixed_sites_and_group_movable_ids() {
    use glui_bytecode::{Content, FragmentShape, Kind};
    let ui = format!("{UI}\npub fn id(n: Node, _: String) {{ n }}");
    let entry = module(
        "example",
        r#"import glui
pub type Model { Model(nodes: List(glui.Node), name: String) }
fn editor(name) { glui.Text("editor") |> glui.id(name) }
fn prefixed(tail) { glui.Row([glui.Text("fixed"), ..tail]) }
pub fn view(m: Model) {
  glui.Column([
    prefixed(m.nodes),
    glui.Column(m.nodes),
    glui.Column([glui.Row([editor(m.name), ..m.nodes])]),
    glui.Column([glui.Row([editor(m.name), editor("other" <> m.name)])]),
    glui.Column([glui.Row([glui.Text("fixed") |> glui.id("x"), editor(m.name)])]),
    glui.Column([glui.Row([editor("fixed"), ..m.nodes])]),
     glui.Column([glui.Row([glui.Text("toolbar")]), editor(m.name)]),
  ])
}"#,
        vec![("glui", "glui", &ui)],
    );
    let view = find_function(&entry, "view").unwrap();
    let (template, _) = View::analyze(&entry, view, false, &[&entry])
        .unwrap()
        .emit(None);
    let sites = &template.subs[0].sites;
    assert_eq!(sites.len(), 18);
    assert!(
        matches!(&sites[2].content, Content::Element { kind: Kind::Text, text, .. } if text == "fixed")
    );
    for (site, parent) in [(3, 1), (5, 4)] {
        assert_eq!(sites[site].parent, Some(parent));
        assert!(matches!(
            sites[site].content,
            Content::Fragment {
                shape: FragmentShape::Children,
                ..
            }
        ));
    }
    for (index, kind) in [
        (14, Kind::Column),
        (15, Kind::Row),
        (16, Kind::Text),
        (17, Kind::Text),
    ] {
        assert!(matches!(sites[index].content, Content::Element { kind: k, .. } if k == kind));
    }
    for (index, parent) in [(7, 6), (9, 8), (11, 10), (13, 12)] {
        let site = &sites[index];
        assert_eq!(site.parent, Some(parent));
        assert!(matches!(
            site.content,
            Content::Fragment {
                shape: FragmentShape::Node,
                ..
            }
        ));
    }
}

#[test]
fn reports_triggers_at_emitted_slots_not_site_indices() {
    let result = report(
        r#"
import glui
pub type Model { Model(text: String, styles: List(Int), children: List(glui.Node)) }
fn helper(s) { glui.Decorated(glui.Text(s), 1) }
fn wrap(n) { n }
pub fn view(m: Model) {
  glui.Column([
    glui.Input(m.text, "hint", fn(_) { 1 }, 2),
    glui.Row([glui.Text("static"),
      glui.Styled(helper(m.text), []),
      glui.Column([glui.Text("head"), ..m.children]),
      glui.Styled(glui.Text("x"), m.styles),
      glui.Row([glui.Input("", m.text, fn(_) { 1 }, 2)]),
      glui.Row([glui.Decorated(glui.Text("x"), 1)]),
      glui.Row([glui.Handle(glui.Text("x"), 1)]),
      glui.Row([glui.OnClick(glui.OnClick(glui.Text("x"), 1), 2)]),
      glui.Row([glui.Text("x") |> wrap]),
      case m.text { s -> glui.Text(s) },
    ]),
  ])
}"#,
        true,
    );
    let fallbacks = result["fallbacks"].as_array().unwrap();
    assert_eq!(
        fallbacks[0],
        json!({"slot":3, "site":4, "parent":2, "root":false,
        "source":"example.gleam:10:19", "reason":"non_primitive_call", "callee":"example.helper"})
    );
    assert_eq!(
        fallbacks
            .iter()
            .map(|f| f["reason"].as_str().unwrap())
            .collect::<Vec<_>>(),
        [
            "non_primitive_call",
            "dynamic_children",
            "dynamic_hint",
            "modifier_unsupported",
            "modifier_unsupported",
            "modifier_unsupported",
            "modifier_unsupported",
        ]
    );
    assert_eq!(fallbacks[6]["callee"], "example.wrap");
    assert_eq!(result["slots"][0]["reads"], json!([0]));
    assert_eq!(result["slots"][1]["kind"], "input");
    assert_eq!(result["slots"][2]["kind"], "click");
    assert_eq!(
        result["summary"],
        json!({"sites":21, "static_elements":13, "fragments":7, "slots":13,
        "fragment_sites":7, "subtemplates":2, "branches":1, "children_branches":0,
        "keyed_sites":0, "row_templates":0, "whole_row_fragments":0,
        "constant_slots":6, "field_slots":6, "whole_model_slots":0, "root_fragment":false,
        "dynamic_attr_slots":0, "dynamic_style_slots":1, "handler_slots":0, "derived_slots":0})
    );
}

#[test]
fn direct_calls_project_fields_through_moves_branches_and_forwarders() {
    let source = r#"import glui
pub type Model { Model(name: String, email: String) }
fn format_user(m: Model) { m.name }
fn inner(_: String, m: Model) { m.name }
fn outer(m: Model) { inner("", m) }
fn choose(m: Model, flag) {
  case flag { True -> m.email False -> m.name }
}
fn moved(m: Model, flag) {
  let alias = case flag { True -> m False -> Model("", "") }
  format_user(alias) <> "!"
}
fn ignore(_: Model) { "constant" }
pub fn view(m: Model) {
  glui.Column([
    glui.Text(format_user(m)),
    glui.Text(outer(m)),
    glui.Text(choose(m, True)),
    glui.Text(moved(m, False)),
    glui.Text(ignore(m)),
    glui.Text(format_user(m) <> m.email),
  ])
}"#;
    let result = report(source, true);
    for (slot, expected) in result["slots"].as_array().unwrap().iter().zip([
        json!([0]),
        json!([0]),
        json!([0, 1]),
        json!([0]),
        json!([]),
        json!([0, 1]),
    ]) {
        assert_eq!(slot["reads"], expected);
        assert!(slot["whole_model_reason"].is_null());
        assert!(slot["whole_model_callee"].is_null());
        assert!(slot["whole_model_source"].is_null());
    }
    assert_eq!(result["summary"]["field_slots"], 5);
    assert_eq!(result["summary"]["constant_slots"], 1);
    assert_eq!(report(source, false)["summary"]["whole_model_slots"], 6);
}

#[test]
fn filter_captures_only_one_copy_of_the_projected_field() {
    let entry = module(
        "example",
        r#"import glui
import gleam/list
pub type Model { Model(rows: List(Int), hidden: Int, unrelated: String) }
fn allows(hidden, i) { hidden != i }
fn table(m: Model) {
  let alias = m
  list.filter(m.rows, fn(i) {
    let Model(hidden:, ..) = alias
    allows(m.hidden, i) && allows(hidden, i)
  })
}
pub fn view(m: Model) {
  glui.Column([glui.Text(case table(m) { [] -> "empty" _ -> "rows" })])
}"#,
        vec![
            ("glui", "glui", UI),
            (
                "gleam_stdlib",
                "gleam/list",
                "pub fn filter(xs: List(a), _: fn(a) -> Bool) { xs }",
            ),
        ],
    );
    let (functions, result) = lower(&entry, true);
    assert_eq!(result["slots"][0]["reads"], json!([0, 1]));
    let table = functions
        .iter()
        .find(|f| f.name == "example.table")
        .unwrap();
    let mut fields = table
        .code
        .iter()
        .enumerate()
        .filter_map(|(pc, op)| match op {
            Op::Field(dst, 0, 1) => Some((pc, *dst)),
            _ => None,
        });
    let (pc, hidden) = fields.next().unwrap();
    assert_eq!(fields.next(), None);
    assert_ne!(hidden, 0);
    assert!(
        table.code[pc + 1..]
            .iter()
            .any(|op| { matches!(op, Op::Closure(_, _, captures) if captures == &[hidden]) })
    );
}

#[test]
fn nested_captures_forward_fields_across_frames_and_distinguish_parameters() {
    let entry = example(
        r#"import glui
import gleam/int
pub type Model { Model(unused: Int, x: Int) }
fn nested(m: Model) { fn(a) { fn(b) { m.x + a + b } } }
fn pair(p: #(Int, Int), m: Model) {
  fn() { case m { Model(x:, ..) -> p.1 + x } }
}
pub fn view(m: Model) {
  glui.Column([
    glui.Text(int.to_string(nested(m)(1)(2))),
    glui.Text(int.to_string(pair(#(1, 2), m)())),
  ])
}"#,
    );
    let (functions, result) = lower(&entry, true);
    for index in 0..2 {
        assert_eq!(result["slots"][index]["reads"], json!([1]));
    }
    let nested = functions
        .iter()
        .find(|f| f.name == "example.nested")
        .unwrap();
    let [Op::Field(x, 0, 1), Op::Closure(_, outer, captures), ..] = &nested.code[..] else {
        panic!("expected a projection before the outer closure");
    };
    assert_eq!(captures, &[*x]);
    assert!(matches!(&functions[usize::from(*outer)].code[0],
        Op::Closure(_, _, args) if args == &[0, 1]));
    let pair = functions.iter().find(|f| f.name == "example.pair").unwrap();
    assert!(matches!(&pair.code[..],
        [Op::Field(a, 0, 1), Op::Field(b, 1, 1), Op::Closure(_, _, args), ..]
        if args == &[*a, *b]));
}

#[test]
fn variant_fields_stay_behind_the_lambda_match() {
    let entry = example(
        r#"import glui
pub type Choice { Some(String) None }
fn choose(x: Choice) { fn() { case x { Some(s) -> s None -> "" } } }
pub fn view(m: Choice) { glui.Column([glui.Text(choose(m)())]) }"#,
    );
    let (functions, result) = lower(&entry, true);
    let choose = functions
        .iter()
        .find(|f| f.name == "example.choose")
        .unwrap();
    assert!(matches!(&choose.code[..], [Op::Closure(_, _, args), ..] if args == &[0]));
    assert!(result["slots"][0]["reads"].is_null());
}

#[test]
fn opaque_closure_projection_requires_a_single_constructor() {
    let result = report(
        r#"import glui
 pub opaque type Model { Model(name: String, other: Int) }
 fn render(m: Model) { fn() { m.name } }
 pub fn view(m: Model) { glui.Column([glui.Text(render(m)())]) }"#,
        true,
    );
    assert_eq!(result["slots"][0]["reads"], json!([0]));

    let result = report(
        r#"import glui
 pub opaque type Choice { A(name: String) B(name: String) }
 fn render(m: Choice) { fn() { m.name } }
 pub fn view(m: Choice) { glui.Column([glui.Text(render(m)())]) }"#,
        true,
    );
    assert!(result["slots"][0]["reads"].is_null());
    assert_eq!(
        result["slots"][0]["whole_model_detail"]["reason"],
        "closure_capture"
    );
}

#[test]
fn passing_a_whole_parameter_inside_a_lambda_is_an_escape_even_for_known_helpers() {
    let result = report(
        r#"import glui
pub type Model { Model(name: String) }
fn name(m: Model) { m.name }
fn capture(m: Model) { fn() { name(m) } }
fn outer(m: Model) { capture(m)() }
pub fn view(m: Model) { glui.Column([glui.Text(outer(m))]) }"#,
        true,
    );
    let slot = &result["slots"][0];
    assert!(slot["reads"].is_null());
    assert_eq!(slot["whole_model_callee"], "example.outer");
    assert_eq!(
        slot["whole_model_detail"],
        json!({
            "function": "example.capture", "reason": "closure_capture"
        })
    );
}

#[test]
fn escapes_and_recursive_calls_keep_the_first_whole_argument() {
    let result = report(
        r#"import glui
pub type Model { Model(name: String) }
fn name(m: Model) { m.name }
fn capture(m: Model) { fn() { m } }
fn identity(m: Model) { m }
fn wrap(m: Model) { [m] }
fn compare(m: Model, other) { m == other }
fn callback(m: Model, f) { f(m) }
fn recur(m: Model) -> String { recur(m) }
fn left(m: Model) -> String { right(m) }
fn right(m: Model) -> String { left(m) }
pub fn view(m: Model) {
  glui.Column([
    glui.Text(capture(m)().name),
    glui.Text(name(m) <> identity(m).name),
    glui.Text(case wrap(m) { [] -> "" _ -> "x" }),
    glui.Text(case compare(m, Model("")) { True -> "y" False -> "n" }),
    glui.Text(callback(m, name)),
    glui.Text(recur(m)),
    glui.Text(left(m)),
    glui.Text({ let f = fn() { name(m) }
                f() }),
  ])
}"#,
        true,
    );
    assert_eq!(result["summary"]["whole_model_slots"], 8);
    for (index, reason) in [
        (0, "closure_capture"),
        (4, "indirect_call"),
        (5, "recursion"),
    ] {
        assert_eq!(
            result["slots"][index]["whole_model_detail"]["reason"],
            reason
        );
    }
    for (index, callee) in [
        "capture", "identity", "wrap", "compare", "callback", "recur", "left", "name",
    ]
    .iter()
    .enumerate()
    {
        let slot = &result["slots"][index];
        assert!(slot["reads"].is_null());
        assert_eq!(slot["whole_model_reason"], "model_arg");
        assert_eq!(slot["whole_model_callee"], format!("example.{callee}"));
        assert!(
            slot["whole_model_source"]
                .as_str()
                .unwrap()
                .starts_with("example.gleam:")
        );
    }
}

#[test]
fn scoped_slot_keeps_first_escape_through_an_alias() {
    let result = report(
        r#"import glui
fn render(s) { glui.Decorated(glui.Text(s), 1) }
pub fn view(model: String) {
  let alias = model
  let first = render(alias)
  glui.Column([first, glui.Text(model)])
}"#,
        true,
    );
    assert_eq!(result["summary"]["root_fragment"], false);
    assert_eq!(result["summary"]["derived_slots"], 0);
    let slot = &result["slots"][0];
    assert_eq!(slot["kind"], "fragment");
    assert_eq!(slot["whole_model_reason"], "model_arg");
    assert_eq!(slot["whole_model_callee"], "example.render");
    assert_eq!(slot["whole_model_source"], "example.gleam:5:22");
    assert!(slot["reads"].is_null());
}

#[test]
fn distinguishes_value_pattern_and_constructor_arguments() {
    let result = report(
        r#"import glui
pub fn view(m: String) {
  glui.Column([
    glui.Text(m),
    glui.Text(case m == "" { True -> "empty" False -> "other" }),
    glui.Text(case m { "" -> "empty" _ -> "other" }),
    glui.Decorated(glui.Text(m), 1),
  ])
}"#,
        false,
    );
    let slots = &result["slots"];
    assert_eq!(slots[0]["whole_model_reason"], "model_value");
    assert_eq!(slots[1]["whole_model_reason"], "model_value");
    assert_eq!(slots[2]["whole_model_reason"], "model_pattern");
    assert_eq!(slots[3]["whole_model_callee"], "glui.Text");
    assert_eq!(slots[3]["callee"], "glui.Decorated");
}

#[test]
fn variant_test_and_unprojectable_closure_require_the_model() {
    let result = report(
        r#"import glui
pub type Model { A(n: Int) B(n: Int) }
pub fn view(m: Model) {
  glui.Column([
    case m { A(_) -> glui.Text("a") B(_) -> glui.Text("b") },
    glui.Input("", "hint", fn(_) { m.n }, m.n),
  ])
}"#,
        false,
    );
    let slots = &result["slots"];
    assert_eq!(slots[0]["whole_model_reason"], "model_variant_match");
    assert_eq!(slots[1]["whole_model_reason"], "model_variant_match");
    assert_eq!(slots[2]["reads"], json!([0]));
}
