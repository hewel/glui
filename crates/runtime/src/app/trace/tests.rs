use crate::app::{NativeExt, Stage};
use glui_vm::Value;
use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
};

use anyhow::Result;
use glui_bytecode::{Content, Function, Kind, Op, Package, Site, Slot, ViewTag};
use serde_json::{Value as Json, json};

use super::*;
use crate::app::{Effects, FrameProfile, window::tests::editor_package};

// Count only allocations on the calling test thread, never other parallel tests.
thread_local! {
    static ALLOCS: Cell<Option<usize>> = const { Cell::new(None) };
}
struct Counting;
#[global_allocator]
static ALLOCATOR: Counting = Counting;

// SAFETY: all allocations and frees forward the original layout to System.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCS.with(|n| n.set(n.get().map(|v| v + 1)));
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

fn package() -> Package {
    let mut package = editor_package();
    package.program.effects = false;
    package.program.subscriptions = None;
    package.program.functions[0].code = vec![Op::Text(0, "initial".into()), Op::Return(0)];
    package.program.functions[1].code = vec![Op::Return(1)];
    package
}

fn stage(package: Package, model: Value, dir: &tempfile::TempDir) -> Result<App> {
    let effects = Effects::at(&package.namespace, dir.path())?;
    let mut app = App::stage(
        package,
        Some(model),
        1,
        effects,
        "main",
        None,
        Default::default(),
    )?;
    app.commit_startup()?;
    Ok(app)
}

impl TraceTest for App {
    fn attach_trace(&mut self) -> Result<tempfile::NamedTempFile> {
        let file = tempfile::NamedTempFile::new()?;
        self.slot_trace = Some(Box::new(SlotTrace::new(file.as_file().try_clone()?)));
        Ok(file)
    }
}

fn records(file: &tempfile::NamedTempFile) -> Vec<Json> {
    let text = std::fs::read_to_string(file.path()).unwrap();
    assert!(!text.contains("private"));
    text.lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

#[test]
fn disabled_update_allocates_nothing() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut app = stage(package(), Value::Int(0), &dir)?;
    app.update(Value::Int(1))?; // warm VM registers
    ALLOCS.set(Some(0));
    let result = app.update(Value::Int(2));
    let count = ALLOCS.replace(None);
    result?;
    assert_eq!(count, Some(0));
    assert!(app.painter.profile().enter(Stage::Update).is_none());
    Ok(())
}

#[test]
fn unchanged_derived_update_allocates_nothing() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut p = package();
    p.program.slots.push(Slot {
        function: 3,
        reads: None,
        owner: 0,
        inputs: vec![],
        kind: glui_bytecode::SlotKind::Derived,
    });
    let text = Value::string("unchanged");
    let mut app = stage(p, text.clone(), &dir)?;
    app.update(text.clone())?;
    ALLOCS.set(Some(0));
    let result = app.update(text);
    let count = ALLOCS.replace(None);
    result?;
    assert_eq!(count, Some(0));
    Ok(())
}

#[test]
fn derived_cutoff_update_allocates_nothing() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut p = package();
    let fun = p.program.functions.len() as u16;
    p.program.functions.push(Function {
        name: "const_derived".into(),
        arity: 1,
        registers: 1,
        code: vec![Op::Int(0, 42), Op::Return(0)],
        locations: vec![],
    });
    p.program.slots.push(Slot {
        function: fun,
        reads: Some(vec![0]),
        owner: 0,
        inputs: vec![],
        kind: glui_bytecode::SlotKind::Derived,
    });
    let m0 = Value::variant(0, vec![Value::Int(0)])?;
    let m1 = Value::variant(0, vec![Value::Int(1)])?;
    let m2 = Value::variant(0, vec![Value::Int(2)])?;
    let mut app = stage(p, m0, &dir)?;
    app.update(m1)?;
    ALLOCS.set(Some(0));
    let result = app.update(m2);
    let count = ALLOCS.replace(None);
    result?;
    assert_eq!(count, Some(0));
    Ok(())
}

fn unchanged_branch(depth: usize) -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (package, model) = crate::app::branch::tests::nested(depth);
    let mut app = stage(package, model.clone(), &dir)?;
    app.update(model.clone())?;
    ALLOCS.set(Some(0));
    let result = app.update(model);
    let count = ALLOCS.replace(None);
    result?;
    assert_eq!(count, Some(0));
    Ok(())
}

#[test]
fn unchanged_branch_update_allocates_nothing() -> Result<()> {
    unchanged_branch(1)
}

#[test]
fn unchanged_nested_branch_update_allocates_nothing() -> Result<()> {
    unchanged_branch(3)
}

#[test]
fn unchanged_keyed_capture_update_allocates_nothing() -> Result<()> {
    use crate::app::branch::tests::keyed::{captured, state};
    let dir = tempfile::tempdir()?;
    let mut app = stage(captured(), state("a", "b", 0), &dir)?;
    app.update(state("a", "b", 1))?;
    let next = state("a", "b", 2);
    ALLOCS.set(Some(0));
    let result = app.update(next);
    let count = ALLOCS.replace(None);
    result?;
    assert_eq!(count, Some(0));
    let file = app.attach_trace()?;
    app.update(state("a", "b", 3))?;
    app.update(state("new", "b", 3))?;
    let lines = records(&file);
    assert_eq!(lines[0]["rows_created"], 0);
    assert_eq!(lines[0]["rows_reused"], 0);
    assert_eq!(lines[0]["row_slots_executed"], 0);
    assert_eq!(lines[1]["row_slots_executed"], 2);
    assert_eq!(lines[1]["executed_slots"], json!([]));
    Ok(())
}

fn labels() -> Package {
    let mut package = package();
    for (slot, (reads, field)) in [(Some(vec![0, 1]), 0), (Some(vec![1]), 1), (None, 1)]
        .into_iter()
        .enumerate()
    {
        package.program.slots.push(Slot {
            function: package.program.functions.len() as u16,
            reads,
            owner: 0,
            inputs: vec![],
            kind: glui_bytecode::SlotKind::Binding,
        });
        package.program.functions.push(Function {
            name: format!("label{slot}"),
            arity: 1,
            registers: 1,
            code: vec![Op::Field(0, 0, field), Op::Return(0)],
            locations: vec![],
        });
        package.template.subs[0].sites.push(Site {
            parent: Some(0),
            content: Content::Element {
                kind: Kind::Text,
                style: 0,
                text: String::new(),
                placeholder: String::new(),
                binding: Some(slot),
                click: None,
                input: None,
            },
            modifiers: vec![],
        });
    }
    package
}

fn model(first: impl Into<String>) -> Value {
    Value::variant(
        0,
        vec![Value::string(first), Value::string("private second")],
    )
    .unwrap()
}

#[test]
fn committed_slots_distinguish_evaluation_from_changes() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut app = stage(labels(), model("private"), &dir)?;
    let file = app.attach_trace()?;
    app.update(model("private"))?;
    let invalid = Value::variant(0, vec![Value::Int(1), Value::string("private second")])?;
    assert!(app.update(invalid).is_err());
    app.update(model("private edit"))?;
    let lines = records(&file);
    assert_eq!(lines.len(), 2);
    for key in [
        "scheduled_slots",
        "executed_slots",
        "changed_targets",
        "changed_fields",
    ] {
        assert_eq!(lines[0][key], json!([]));
    }
    assert_eq!(lines[0]["whole_model_changed"], false);
    let update = &lines[1];
    assert_eq!(update["turn"], 2);
    assert_eq!(update["whole_model_changed"], true);
    assert_eq!(update["whole_model_conservative"], false);
    assert_eq!(update["changed_fields"], json!([0]));
    assert_eq!(update["conservative_fields"], json!([]));
    assert_eq!(update["scheduled_slots"], json!([0, 2]));
    assert_eq!(update["executed_slots"], json!([0, 2]));
    assert_eq!(update["changed_targets"], json!(["Label@1"]));
    Ok(())
}

#[test]
fn exhausted_comparisons_are_conservative_not_proven_changes() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let expensive = || model("x".repeat(1_100_000));
    let mut app = stage(labels(), expensive(), &dir)?;
    let file = app.attach_trace()?;
    app.update(expensive())?;
    let line = &records(&file)[0];
    assert_eq!(line["whole_model_changed"], true);
    assert_eq!(line["whole_model_conservative"], true);
    assert_eq!(line["changed_fields"], json!([0]));
    assert_eq!(line["conservative_fields"], json!([0]));
    assert_eq!(line["executed_slots"], json!([0, 2]));
    assert_eq!(line["changed_targets"], json!([]));
    Ok(())
}

#[test]
fn keyed_placements_exclude_retained_rows_and_share_frame_counters() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut package = package();
    package.template.subs[0].sites[0].content = Content::Fragment {
        slot: 0,
        shape: glui_bytecode::FragmentShape::Node,
    };
    package.program.slots.push(Slot {
        function: 3,
        reads: None,
        owner: 0,
        inputs: vec![],
        kind: glui_bytecode::SlotKind::Binding,
    });
    package.program.functions[2].code = vec![Op::Closure(0, 3, vec![0]), Op::Return(0)];
    package.program.functions.push(Function {
        name: "shell_handler".into(),
        arity: 1,
        registers: 1,
        code: vec![Op::Closure(0, 1, vec![0]), Op::Return(0)],
        locations: vec![],
    });
    let empty = Value::variant(ViewTag::Keyed as u16, vec![Value::sequence(vec![])?])?;
    let mut app = stage(package, empty, &dir)?;
    let row = Value::variant(ViewTag::Text as u16, vec![Value::string("private row")])?;
    let renderer = app.vm.call(2, &[&row])?;
    let keyed = |keys: &[i64]| {
        let rows = keys
            .iter()
            .map(|&key| Value::variant(0, vec![Value::Int(key), renderer.clone()]).unwrap())
            .collect();
        Value::variant(ViewTag::Keyed as u16, vec![Value::sequence(rows).unwrap()]).unwrap()
    };
    let old = app.vm.call(4, &[&Value::Int(1)])?;
    let new = app.vm.call(4, &[&Value::Int(2)])?;
    let shell = |keys: &[i64], handler: &Value| {
        Value::variant(
            ViewTag::Handle as u16,
            vec![
                keyed(keys),
                Value::string("click"),
                Value::Bool(false),
                handler.clone(),
            ],
        )
    };
    let file = app.attach_trace()?;
    let profile = FrameProfile::enabled();
    app.painter.set_profile(profile.clone());
    app.update(shell(&[1, 2], &old)?)?;
    app.update(shell(&[2, 3], &old)?)?;
    let lines = records(&file);
    assert_eq!(lines[0]["fragment_nodes"], 3);
    assert_eq!(lines[1]["fragment_nodes"], 2);
    assert_eq!(lines[1]["rows_created"], 1);
    assert_eq!(lines[1]["rows_removed"], 1);
    assert_eq!(lines[1]["rows_reused"], 1);
    assert_eq!(lines[1]["changed_targets"], json!(["Fragment@0"]));
    let c = profile.take();
    assert_eq!(c.rows_created, 3);
    assert_eq!(
        (c.full_replace, c.retained_tail, c.mixed_structural),
        (1, 0, 1)
    );
    assert_eq!(c.reorder_with_placed_shell, 0);
    let scratch = 3 * size_of::<u16>() as u64;
    assert_eq!(c.commit_scratch_bytes, scratch);

    app.update(shell(&[3, 2], &new)?)?;
    let callback = &app.scene.nodes[0].attrs.handlers[0].callback;
    assert_eq!(app.vm.same_bounded(callback, &new, 100), Some(true));
    assert_eq!(app.vm.same_bounded(callback, &old, 100), Some(false));
    let c = profile.take();
    assert_eq!((c.mixed_structural, c.reorder_with_placed_shell), (1, 1));
    assert_eq!((c.pure_reorder, c.commit_scratch_bytes), (0, scratch));
    assert_eq!((c.placed_nodes, c.retained_nodes), (1, 2));

    app.update(keyed(&[4, 3, 2]))?;
    let c = profile.take();
    assert_eq!(
        (c.retained_tail, c.full_replace, c.commit_scratch_bytes),
        (1, 0, 0)
    );
    Ok(())
}

#[test]
fn secondary_windows_share_turn_order_and_use_their_own_key() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut app = stage(package(), Value::Int(0), &dir)?;
    let file = app.attach_trace()?;
    let (mut child, ()) = app.secondary("editor", |_| Ok(()))?;
    child.update(Value::Int(1))?;
    app.update(Value::Int(2))?;
    let lines = records(&file);
    assert_eq!(lines[0]["window"], "editor");
    assert_eq!(lines[1]["window"], "main");
    assert_eq!(lines[1]["turn"], 2);
    Ok(())
}
