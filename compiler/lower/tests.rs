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
  Column(List(Node))
  Row(List(Node))
  Styled(Node, List(Int))
  OnClick(Node, Int)
  Decorated(Node, Int)
  Handle(Node, Int)
  Input(String, String, fn(String) -> Int, Int)
}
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

fn emit<'a>(
    entry: &'a Module,
    scoped: &ScopedSlot<'a>,
    project_model: bool,
) -> (Function, Reads<'a>) {
    let view = find_function(entry, "view").unwrap();
    let mut work = Worklist::new(&[entry]);
    let mut reads = Ok(BTreeSet::new());
    let mut emitter = Emitter::new(
        &mut work,
        &mut reads,
        project_model,
        None,
        scoped.module,
        &view.arguments,
        view.location,
    )
    .unwrap();
    let mut source = scoped.module;
    emitter.slot(scoped, &mut source).unwrap();
    let (function, _) = emitter
        .finish("slot".into(), scoped.expr.location())
        .unwrap();
    (function, reads)
}

fn report(source: &str, project_model: bool) -> Value {
    let entry = example(source);
    let view = find_function(&entry, "view").unwrap();
    let mut report = Report::default();
    let (template, scoped) = View::analyze(&entry, view, false, &[&entry])
        .unwrap()
        .emit(Some(&mut report));
    let mut slots = Vec::new();
    for expression in &scoped {
        let (_, reads) = emit(&entry, expression, project_model);
        slots.push(slot(0, reads, slots.len(), Some(&mut report)));
    }
    report.json(&entry, &template, &slots)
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
    let (_, slots) = View::analyze(&entry, view, false, &[&entry])
        .unwrap()
        .emit(None);
    let [block] = slots.as_slice() else {
        panic!("expected one label")
    };
    let Expr::Block { statements, .. } = block.expr else {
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
        });
    }
    assert_ne!(bindings[0].id(), bindings[1].id());
    let TypedStatement::Expression(expr) = statements.last() else {
        panic!("expected x")
    };
    let scoped = ScopedSlot {
        module: &entry,
        expr,
        env: ScopeEnv::ScopedExpr { bindings },
    };
    let (expected, block_reads) = emit(&entry, block, true);
    let (actual, reads) = emit(&entry, &scoped, true);
    assert_eq!(json!(actual), json!(expected));
    let projected = slot(0, reads, 0, None).reads;
    assert_eq!(projected, slot(0, block_reads, 0, None).reads);
    assert_eq!(projected, Some(vec![1]));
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
            assert!(matches!(root.env, ScopeEnv::Body(_)));
            let (function, reads) = emit(&entry, root, true);
            assert_eq!(
                matches!(function.code.last(), Some(Op::TailCall(..))),
                tail_call
            );
            let slot = slot(0, reads, 0, Some(&mut report));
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
    assert_eq!(result["summary"]["slots"], 3);
    assert_eq!(result["slots"][0]["site"], 2);
    assert_eq!(result["slots"][0]["reads"], json!([1]));
    assert_eq!(result["slots"][1]["reads"], json!([0]));
    assert_eq!(result["slots"][2]["reads"], json!([0]));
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
    assert_eq!(result["summary"]["fragments"], 2);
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
fn unsafe_prefixes_keep_the_whole_body() {
    for prefix in [
        r#"let _ = panic as "boom""#,
        "let total = model.a * model.b",
        "let assert True = model.a == 0",
        "let _ = helper(model)",
        "helper(model)",
        "let f = fn(_) { model.a }\n let _ = #(f, f)",
        "let _ = <<model.a>>",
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
fn reports_triggers_at_emitted_slots_not_site_indices() {
    let result = report(
        r#"
import glui
pub type Model { Model(text: String, styles: List(Int), children: List(glui.Node)) }
fn helper(s) { glui.Text(s) }
fn wrap(n) { n }
pub fn view(m: Model) {
  glui.Column([
    glui.Input(m.text, "hint", fn(_) { 1 }, 2),
    glui.Row([glui.Text("static"),
      glui.Styled(helper(m.text), []),
      glui.Column([glui.Text("head"), ..m.children]),
      glui.Styled(glui.Text("x"), m.styles),
      glui.Input("", m.text, fn(_) { 1 }, 2),
      glui.Decorated(glui.Text("x"), 1),
      glui.Handle(glui.Text("x"), 1),
      glui.OnClick(glui.OnClick(glui.Text("x"), 1), 2),
      glui.Text("x") |> wrap,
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
            "dynamic_style",
            "dynamic_hint",
            "modifier_unsupported",
            "modifier_unsupported",
            "modifier_unsupported",
            "modifier_unsupported",
            "expression",
        ]
    );
    assert_eq!(fallbacks[7]["callee"], "example.wrap");
    assert_eq!(result["slots"][0]["reads"], json!([0]));
    assert_eq!(result["slots"][1]["kind"], "input");
    assert_eq!(result["slots"][2]["kind"], "click");
    assert_eq!(
        result["summary"],
        json!({"sites":13, "static_elements":4, "fragments":9, "slots":12,
        "constant_slots":6, "field_slots":6, "whole_model_slots":0, "root_fragment":false})
    );
}

#[test]
fn scoped_slot_keeps_first_escape_through_an_alias() {
    let result = report(
        r#"import glui
fn render(s) { glui.Text(s) }
pub fn view(model: String) {
  let alias = model
  let first = render(alias)
  glui.Column([first, glui.Text(model)])
}"#,
        true,
    );
    assert_eq!(result["summary"]["root_fragment"], true);
    let slot = &result["slots"][0];
    assert_eq!(slot["fallback_reason"], "scoped_view");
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
