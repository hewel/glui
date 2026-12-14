use super::{super::view::View, *};
use crate::{build::Origin, type_::tests::compile_module};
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

fn report(source: &str, project_model: bool) -> Value {
    let ast = compile_module("example", source, None, vec![("glui", "glui", UI)])
        .expect("the test app itself must type check");
    let entry = Module {
        name: ast.name.clone(),
        code: source.into(),
        mtime: std::time::SystemTime::UNIX_EPOCH,
        input_path: "src/example.gleam".into(),
        origin: Origin::Src,
        ast,
        extra: Default::default(),
        dependencies: Vec::new(),
    };
    let view = find_function(&entry, "view").unwrap();
    let Some(TypedStatement::Expression(root)) = view.body.last() else {
        panic!("expected a final expression");
    };
    let mut report = Report::default();
    let scoped = view.body.len() > 1;
    let (template, expressions) = View::analyze(root, scoped.then_some("scoped_view"), &[&entry])
        .unwrap()
        .emit(Some(&mut report));
    let mut work = Worklist::new(&[&entry]);
    let mut slots = Vec::new();
    for expr in expressions {
        let mut reads = Ok(BTreeSet::new());
        let mut emitter = Emitter::new(
            &mut work,
            &mut reads,
            project_model,
            None,
            &entry,
            &view.arguments,
            view.location,
        )
        .unwrap();
        emitter.bind_model();
        if scoped {
            emitter
                .function_body(view.body.iter(), view.location)
                .unwrap();
        } else {
            emitter.return_expr(expr).unwrap();
        }
        slots.push(slot(0, reads, slots.len(), Some(&mut report)));
    }
    report.json(&entry, &template, &slots)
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
