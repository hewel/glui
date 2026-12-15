use super::*;
use crate::app::{
    App, Effects, FrameProfile, Identity, NodeId, Scene, fragment::retained_size, paint::Painter,
    test_seed::Seed, window::input::Input,
};
use glui_bytecode::{
    Kind, Package,
    abi::{Attribute, TUPLE},
};
use serde_json::Value as Json;
use std::{collections::HashMap, path::PathBuf};

fn fixture(name: &str, mode: &str) -> PathBuf {
    PathBuf::from(std::env::var_os("GLUI_DIFFERENTIAL").unwrap()).join(format!("{name}-{mode}"))
}

fn compiled(name: &str, mode: &str) -> Result<Package> {
    let bytes = std::fs::read(fixture(name, mode).join("application.glui"))?;
    Package::decode(&bytes).map_err(anyhow::Error::msg)
}

fn mount(name: &str, mode: &str, dir: &tempfile::TempDir, model: Option<Value>) -> Result<App> {
    let package = compiled(name, mode)?;
    let effects = Effects::at(&package.namespace, dir.path())?;
    App::new(package, model, 1, effects, "test", None)
}

fn pair(name: &str, dir: &tempfile::TempDir) -> Result<[App; 2]> {
    let mut apps = [
        mount(name, "template", dir, None)?,
        mount(name, "fragment", dir, None)?,
    ];
    parity(&mut apps)?;
    Ok(apps)
}

// Compare parent and focus by scene position, not template site or allocated ID.
// Handler equality covers name/phase; exercise callback captures via dispatch.
fn parity([a, b]: &mut [App; 2]) -> Result<()> {
    assert!(a.vm.same(&a.model, &b.model)?);
    assert_eq!(a.scene.nodes.len(), b.scene.nodes.len());
    for app in [&*a, &*b] {
        assert_eq!(app.scene.bytes, retained_size(&app.scene.nodes));
    }
    let focused = |app: &App| app.focused.map(|id| app.scene.index[&id]);
    assert_eq!(focused(a), focused(b));
    assert_eq!(resolved(&a.scene), resolved(&b.scene));
    for (i, (x, y)) in a.scene.nodes.iter().zip(&b.scene.nodes).enumerate() {
        assert_eq!(
            (x.parent, x.kind, &x.text, &x.placeholder),
            (y.parent, y.kind, &y.text, &y.placeholder),
            "node {i}"
        );
        assert!(x.attrs == y.attrs, "attributes at {i}: {}", x.text);
        assert_eq!(x.input.is_some(), y.input.is_some());
        match (&x.click, &y.click) {
            (Some(left), Some(right)) => assert!(a.vm.same(left, right)?, "message at {i}"),
            (None, None) => (),
            _ => panic!("click mismatch at {i}"),
        }
    }
    Ok(())
}

fn button(app: &App, label: &str) -> NodeId {
    app.scene
        .nodes
        .iter()
        .find(|n| n.kind == Kind::Button && n.text == label)
        .unwrap()
        .id
}

fn click(apps: &mut [App; 2], label: &str) -> Result<()> {
    for app in &mut *apps {
        app.activate(button(app, label))?;
    }
    parity(apps)
}

fn reject(apps: &mut [App; 2], label: &str, reason: &str) -> Result<()> {
    for i in 0..2 {
        let app = &mut apps[i];
        let ids = app.scene.index.clone();
        let prior = app.model.clone();
        let error = app.activate(button(app, label)).unwrap_err();
        assert_eq!(error.root_cause().to_string(), reason, "{label}: {error:#}");
        assert!(app.vm.same(&prior, &app.model)?);
        assert_eq!(app.scene.index, ids);
        // Compare immediately, while the other scene is still untouched.
        parity(apps)?;
    }
    Ok(())
}

// The compiler gate supplies two real packages from the same source. Compare
// data, not VM-local function indices or slot-specific error contexts.
#[test]
#[ignore = "requires packages built by scripts/check-compiler.sh"]
fn compiled_view_semantics() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut apps = pair("semantics", &dir)?;
    let control = |app: &App, kind, label: &str, index| {
        app.scene
            .nodes
            .iter()
            .filter(|n| n.kind == kind && n.text == label)
            .nth(index)
            .unwrap()
            .id
    };
    for (mode, app) in ["template", "fragment"].into_iter().zip(&mut apps) {
        let both = control(app, Kind::Button, "both", 0);
        let msg = app.scene.node(both).unwrap().click.clone().unwrap();
        app.vm.begin();
        let bad = app.vm.call(app.vm.program().update, &[&app.model, &msg])?;
        let error = mount("semantics", mode, &dir, Some(bad))
            .err()
            .expect("mount must trap");
        assert_eq!(error.root_cause().to_string(), "change failed");
    }
    for (label, reason) in [
        ("order", "later slot"),
        ("both", "change failed"),
        ("submit", "submit failed"),
        ("overflow", "integer multiplication overflow"),
        ("assert", "let assert pattern did not match"),
        ("unused", "unexpected evaluation"),
    ] {
        reject(&mut apps, label, reason)?;
        click(&mut apps, "Select")?;
        assert_eq!(apps[0].model.field(2)?.text()?, "click:A");
        assert_eq!(apps[0].scene.nodes[1].text, "click:A");
    }

    let controls = apps.each_ref().map(|app| {
        [
            button(app, "replace"),
            control(app, Kind::Button, "Select", 0),
            control(app, Kind::Button, "Select", 1),
            control(app, Kind::Input, "Select", 0),
            control(app, Kind::Input, "Select", 1),
        ]
    });
    for (index, edit, expected) in [
        (0, None, "click:A"),
        (1, None, "click:C"),
        (2, None, "click:B"),
        (3, Some("one"), "input:C:one"),
        (4, Some("two"), "input:B:two"),
        (3, None, "submit:C"),
        (4, None, "submit:B"),
    ] {
        for (app, ids) in apps.iter_mut().zip(&controls) {
            let id = ids[index];
            if let Some(text) = edit {
                app.input(id, text.to_owned().into())?;
                assert_eq!(app.scene.node(id).unwrap().text, text);
            } else {
                app.activate(id)?;
            }
            assert_eq!(app.scene.nodes[1].text, expected);
            assert_eq!(app.model.field(2)?.text()?, expected);
        }
        parity(&mut apps)?;
    }
    Ok(())
}

#[test]
#[ignore = "requires packages built by scripts/check-compiler.sh"]
fn compiled_view_modifiers() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut apps = pair("modifiers", &dir)?;
    let mut inputs = [Input::headless(), Input::headless()];
    let editors = apps.each_ref().map(|app| {
        app.scene
            .nodes
            .iter()
            .find(|n| n.kind == Kind::Input)
            .unwrap()
            .id
    });
    let containers = apps.each_ref().map(|app| {
        let editor = app
            .scene
            .nodes
            .iter()
            .find(|n| n.kind == Kind::Input)
            .unwrap();
        app.scene.nodes[editor.parent.unwrap()].id
    });
    for ((app, input), id) in apps.iter_mut().zip(&mut inputs).zip(editors) {
        input.focus_headless(app, Some(id))?;
        input.fill(app, id, "edited")?;
        input.press(app, "Shift+ArrowLeft")?;
        input.settle_headless(app)?;
        app.painter.set_preedit(id, "ime".into(), None);
        app.size = (320, 80);
        app.painter.prepare(&app.scene, app.size, 1.);
        assert!(app.painter.scroll_to(app.scene.nodes[0].id, 0, 10));
    }
    parity(&mut apps)?;
    for dark in [false, true, false] {
        for (((app, input), id), parent) in apps
            .iter_mut()
            .zip(&mut inputs)
            .zip(editors)
            .zip(containers)
        {
            input.settle_headless(app)?;
            app.painter.prepare(&app.scene, app.size, 1.);
            assert!(app.painter.is_composing());
            assert_eq!(
                app.painter.scroll_range(app.scene.nodes[0].id).unwrap().0.y,
                10.
            );
            assert_eq!(app.focused, Some(id));
            assert_eq!(input.selection(app, id), Some((6, 5)));
            let editor = app.scene.node(id).unwrap();
            assert_eq!(app.scene.nodes[editor.parent.unwrap()].id, parent);
            assert_eq!(editor.text, "edited");
            let styles = resolved(&app.scene);
            let container = &styles[editor.parent.unwrap()];
            assert_eq!(container.gap_x, if dark { 7. } else { 3. });
            assert_eq!(container.opacity, Some(0.8));
            let attrs = |text: &str| {
                &app.scene
                    .nodes
                    .iter()
                    .find(|n| n.text == text)
                    .unwrap()
                    .attrs
            };
            assert_eq!(attrs("outer").label, "edited");
            assert_eq!(attrs("inner").label, "last");
            assert_eq!(
                (attrs("flag").disabled, attrs("flag").selected),
                (!dark, dark)
            );
        }
        for (name, stopped, log) in [
            (
                "click",
                dark,
                if dark { "<Cselected" } else { "<CdisabledB>" },
            ),
            (
                "pointer_down",
                false,
                if dark {
                    "<CselectedP:selected"
                } else {
                    "<CdisabledB>P:disabled"
                },
            ),
        ] {
            for app in &mut apps {
                assert_eq!(app.dispatch(button(app, "target"), name, ":")?, stopped);
                assert_eq!(app.model.field(2)?.text()?, log);
            }
            parity(&mut apps)?;
        }
        reject(
            &mut apps,
            "invalid",
            "invalid a11y_live: expected off, polite, or assertive",
        )?;
        click(&mut apps, "toggle")?;
    }
    reject(&mut apps, "short", "invalid span boundary")?;
    for ((app, input), id) in apps.iter_mut().zip(&mut inputs).zip(editors) {
        app.painter.clear_preedit();
        input.press(app, "Ctrl+Z")?;
        assert_eq!(app.scene.node(id).unwrap().text, "initial");
    }
    parity(&mut apps)?;
    // Capture toggles dark and resets the log. Bubble sees the pre-toggle
    // callback for this dispatch, and the replacement on the next dispatch.
    for expected in ["selected", "disabled"] {
        for app in &mut apps {
            assert!(!app.dispatch(button(app, "snapshot"), "click", "")?);
            assert_eq!(app.model.field(2)?.text()?, expected);
        }
        parity(&mut apps)?;
    }
    Ok(())
}

#[test]
#[ignore = "requires packages built by scripts/check-compiler.sh"]
fn compiled_view_continuation() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut apps = pair("continuation", &dir)?;
    let mut inputs = [Input::headless(), Input::headless()];
    let roots = apps
        .each_ref()
        .map(|app| (app.scene.nodes[1].id, app.scene.nodes[2].id));
    for ((app, input), (root, editor)) in apps.iter_mut().zip(&mut inputs).zip(roots) {
        app.size = (360, 400);
        input.focus_headless(app, Some(editor))?;
        input.fill(app, editor, "edited")?;
        input.press(app, "Shift+ArrowLeft")?;
        input.settle_headless(app)?;
        app.painter.set_preedit(editor, "ime".into(), None);
        app.painter.prepare(&app.scene, app.size, 1.);
        assert!(app.painter.scroll_to(root, 0, 10));
    }
    for action in ["compiled", "opaque"] {
        click(&mut apps, action)?;
        for ((app, input), (root, editor)) in apps.iter_mut().zip(&mut inputs).zip(roots) {
            input.settle_headless(app)?;
            app.painter.prepare(&app.scene, app.size, 1.);
            assert_eq!(app.scene.nodes[1].id, root);
            assert_eq!(app.focused, Some(editor));
            assert_eq!(input.selection(app, editor), Some((6, 5)));
            assert!(app.painter.is_composing());
            assert_eq!(app.painter.scroll_range(root).unwrap().0.y, 10.);
            let target = button(app, "target");
            assert!(!app.dispatch(target, "click", "")?);
            let node = app.scene.node(target).unwrap();
            assert_eq!(
                node.attrs.label,
                if action == "compiled" {
                    "first!"
                } else {
                    "first!!"
                }
            );
            assert_eq!(resolved(&app.scene)[app.scene.index[&target]].gap_x, 4.);
        }
        parity(&mut apps)?;
    }
    reject(&mut apps, "both", "arm first")?;
    reject(&mut apps, "outer", "outer last")?;
    for ((app, input), (_, editor)) in apps.iter_mut().zip(&mut inputs).zip(roots) {
        app.painter.clear_preedit();
        input.press(app, "Ctrl+Z")?;
        assert_eq!(app.scene.node(editor).unwrap().text, "initial");
        input.fill(app, editor, "edited")?;
    }
    click(&mut apps, "compiled")?;
    for action in ["rename", "other"] {
        let before = apps
            .each_ref()
            .map(|app| (app.scene.nodes[1].id, app.scene.nodes[2].id));
        for ((app, input), (root, editor)) in apps.iter_mut().zip(&mut inputs).zip(before) {
            input.focus_headless(app, Some(editor))?;
            input.press(app, "Shift+ArrowLeft")?;
            input.settle_headless(app)?;
            app.painter.set_preedit(editor, "ime".into(), None);
            app.painter.prepare(&app.scene, app.size, 1.);
            assert!(app.painter.scroll_to(root, 0, 20));
        }
        click(&mut apps, action)?;
        for ((app, input), (root, editor)) in apps.iter_mut().zip(&mut inputs).zip(before) {
            // Publication clears stale focus before normal autofocus runs.
            assert_eq!(app.focused, None);
            assert!(!app.painter.is_composing());
            input.settle_headless(app)?;
            app.painter.prepare(&app.scene, app.size, 1.);
            assert!(app.scene.node(root).is_none());
            assert!(app.scene.node(editor).is_none());
            assert_eq!(input.selection(app, editor), None);
            let new = &app.scene.nodes[1];
            assert_eq!(new.attrs.id, "b");
            if action == "rename" {
                assert_eq!(app.painter.scroll_range(new.id).unwrap().0.y, 0.);
                let fresh = app.scene.nodes[2].id;
                assert_eq!(input.selection(app, fresh), Some((6, 6)));
                input.focus_headless(app, Some(fresh))?;
                input.press(app, "Ctrl+Z")?;
                assert_eq!(app.scene.node(fresh).unwrap().text, "edited");
            } else {
                assert_eq!(new.kind, Kind::Row);
            }
        }
    }
    Ok(())
}

#[test]
#[ignore = "requires packages built by scripts/check-compiler.sh"]
fn compiled_view_structural() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut apps = pair("structural", &dir)?;
    let trace = apps[0].attach_trace()?;
    for action in ["tick", "messages", "tick", "home", "one"] {
        click(&mut apps, action)?;
    }
    let old = apps[0].scene.nodes[1].id;
    click(&mut apps, "two")?;
    assert_ne!(apps[0].scene.nodes[1].id, old);
    let turns = std::fs::read_to_string(trace.path())?
        .lines()
        .map(serde_json::from_str::<Json>)
        .collect::<Result<Vec<_>, _>>()?;
    for i in [0, 2] {
        assert_eq!(turns[i]["executed_slots"], serde_json::json!([]));
    }
    Ok(())
}

#[test]
#[ignore = "requires packages built by scripts/check-compiler.sh"]
fn compiled_view_branches() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut apps = pair("branches", &dir)?;
    let trace = apps[0].attach_trace()?;
    for (action, text) in [
        ("change", "second:safe"),
        ("other", "third!safe"),
        ("guard", "outer"),
        ("return", "first:safe"),
        ("leave", "outer"),
        ("return", "first:safe"),
    ] {
        click(&mut apps, action)?;
        let nodes = &apps[0].scene.nodes;
        if text == "outer" {
            assert_eq!(nodes[1].text, text);
        } else {
            assert_eq!(nodes[2].text, text);
            assert_eq!(nodes[3].text, text);
            assert_eq!(
                nodes[4].text,
                format!("{} nested", text.split([':', '!']).next().unwrap())
            );
        }
    }
    let turns = std::fs::read_to_string(trace.path())?
        .lines()
        .map(serde_json::from_str::<Json>)
        .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(turns.len(), 6);
    for (turn, expected) in turns.iter().zip([
        serde_json::json!([0, 1, 2, 3, 5]),
        serde_json::json!([0, 1, 2, 3, 5]),
        serde_json::json!([0]),
        serde_json::json!([0, 1, 2, 3, 4, 5]),
        serde_json::json!([0, 7]),
        serde_json::json!([0, 1, 2, 3, 4, 5]),
    ]) {
        assert_eq!(turn["executed_slots"], expected);
    }
    reject(&mut apps, "nested", "nested failure")?;
    reject(&mut apps, "both", "first subject")?;
    reject(&mut apps, "second", "second subject")
}

#[test]
#[ignore = "requires packages built by scripts/check-compiler.sh"]
fn compiled_view_derived() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut apps = pair("derived", &dir)?;
    let trace = apps[0].attach_trace()?;
    let slots = &apps[0].vm.program().slots;
    let graph = slots[..11]
        .iter()
        .map(|s| (s.kind, s.reads.as_deref(), s.inputs.as_slice()))
        .collect::<Vec<_>>();
    use glui_bytecode::SlotKind::{Binding, Derived};
    let expected: &[(
        glui_bytecode::SlotKind,
        Option<&[u16]>,
        &[glui_bytecode::SlotInput],
    )] = &[
        (Derived, Some(&[0][..]), &[][..]),
        (
            Derived,
            Some(&[1][..]),
            &[glui_bytecode::SlotInput::Derived(0)][..],
        ),
        (
            Binding,
            Some(&[][..]),
            &[glui_bytecode::SlotInput::Derived(1)][..],
        ),
        (Derived, Some(&[2, 3][..]), &[][..]),
        (
            Binding,
            Some(&[][..]),
            &[glui_bytecode::SlotInput::Derived(3)][..],
        ),
        (
            Binding,
            Some(&[][..]),
            &[glui_bytecode::SlotInput::Derived(3)][..],
        ),
        (Derived, Some(&[0][..]), &[][..]),
        (
            Binding,
            Some(&[][..]),
            &[glui_bytecode::SlotInput::Derived(6)][..],
        ),
        (
            Binding,
            Some(&[][..]),
            &[glui_bytecode::SlotInput::Derived(6)][..],
        ),
        (Derived, Some(&[4][..]), &[][..]),
        (
            Binding,
            Some(&[][..]),
            &[glui_bytecode::SlotInput::Derived(9)][..],
        ),
    ];
    assert_eq!(graph, expected);
    for label in ["nudge", "scroll", "replace", "buy"] {
        click(&mut apps, label)?;
    }
    let nodes = &apps[0].scene.nodes;
    assert_eq!(nodes[1].text, "5");
    assert_eq!(nodes[3].text, "left:21");
    assert_eq!(nodes[4].text, "right:21");
    assert_eq!(nodes[6].text, "11");
    assert_eq!(nodes[7].text, "12");
    assert_eq!(nodes[8].text, "safe");
    let turns = std::fs::read_to_string(trace.path())?
        .lines()
        .map(serde_json::from_str::<Json>)
        .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(turns[0]["derived_equal_cutoffs"], 1);
    assert_eq!(turns.len(), 4);
    for (turn, expected) in turns.iter().zip([
        serde_json::json!([0, 6, 7, 8]),
        serde_json::json!([0, 1, 2, 6, 7, 8]),
        serde_json::json!([1, 2]),
        serde_json::json!([3, 4, 5]),
    ]) {
        assert_eq!(turn["executed_slots"], expected);
    }
    reject(&mut apps, "fail", "chosen failure")
}

#[test]
#[ignore = "requires packages built by scripts/check-compiler.sh"]
fn compiled_view_random() -> Result<()> {
    let dir = tempfile::tempdir()?;
    for mode in ["template", "fragment"] {
        let mut app = mount("random", mode, &dir, None)?;
        let trace = app.attach_trace()?;
        app.activate(button(&app, "again"))?;
        assert_eq!(app.scene.nodes[1].text, app.scene.nodes[2].text);
        let turn: Json = serde_json::from_str(&std::fs::read_to_string(trace.path())?)?;
        assert_eq!(turn["executed_slots"], serde_json::json!([0]));
        assert!(
            app.vm
                .program()
                .slots
                .iter()
                .all(|s| s.kind == glui_bytecode::SlotKind::Binding)
        );
    }
    Ok(())
}

#[test]
#[ignore = "requires packages built by scripts/check-compiler.sh"]
fn compiled_view_order_rows() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut apps = pair("order_rows", &dir)?;
    let trace = apps[0].attach_trace()?;
    click(&mut apps, "move")?;
    let turn: Json = serde_json::from_str(&std::fs::read_to_string(trace.path())?)?;
    assert_eq!(turn["rows_reused"], 2);
    assert_eq!(turn["rows_created"], 0);
    assert_eq!(turn["row_slots_executed"], 0);
    reject(&mut apps, "fail", "avatar")?;
    click(&mut apps, "hide")?;
    click(&mut apps, "restore")?;
    for app in &mut apps {
        let row = app.scene.nodes.iter().find(|n| n.render.is_some()).unwrap();
        app.dispatch(row.id, "click", "")?;
        assert!(matches!(app.model.field(1)?, Value::Bool(true)));
    }
    parity(&mut apps)
}

#[test]
#[ignore = "requires packages built by scripts/check-compiler.sh"]
fn compiled_view_keyed_order() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut apps = pair("keyed_order", &dir)?;
    let trace = apps[0].attach_trace()?;
    for app in &apps {
        let keys: Vec<_> = app
            .scene
            .nodes
            .iter()
            .filter_map(|n| match &n.identity {
                Identity::StringKey(key) => Some(key.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(keys, ["-1", "-2", "a!"]);
    }
    for (action, text) in [
        ("count", "before1!"),
        ("count", "before1?"),
        ("edit", "after1?"),
    ] {
        click(&mut apps, action)?;
        assert!(apps[0].scene.nodes.iter().any(|n| n.text == text));
    }
    let trace = std::fs::read_to_string(trace.path())?;
    let turns = trace
        .lines()
        .map(serde_json::from_str::<Json>)
        .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(turns[0]["derived_equal_cutoffs"], 1);
    assert_eq!(turns[0]["row_slots_executed"], 0);
    for turn in &turns[1..] {
        assert!(turn["row_slots_executed"].as_u64().unwrap() > 0);
    }
    for (action, reason) in [
        ("items", "items first"),
        ("factory", "key factory"),
        ("key", "later key"),
        ("first", "first row"),
        ("style", "outer style"),
        ("sub", "subscription"),
        ("second", "duplicate sibling key StringKey(\"-1\")"),
    ] {
        reject(&mut apps, action, reason)?;
    }
    Ok(())
}

#[test]
#[ignore = "requires packages built by scripts/check-compiler.sh"]
fn compiled_view_strict() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut apps = pair("strict", &dir)?;
    click(&mut apps, "rename")?;
    for (label, reason, total) in [
        ("unused", "unused let", 14),
        ("both", "child panic", 21),
        ("parent", "parent style", 28),
        ("args", "first argument", 35),
    ] {
        let nodes = &apps[0].scene.nodes;
        assert_eq!(nodes[1].text, "after");
        assert_eq!(nodes[2].text, format!("left:{total}"));
        assert_eq!(nodes[3].text, format!("right:{total}"));
        reject(&mut apps, label, reason)?;
        click(&mut apps, "buy")?;
        assert_eq!(apps[0].scene.nodes[2].text, format!("left:{}", total + 7));
    }
    Ok(())
}

#[test]
#[ignore = "requires packages built by scripts/check-compiler.sh"]
fn compiled_view_children() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut apps = pair("children", &dir)?;
    let report: Json = serde_json::from_slice(&std::fs::read(
        fixture("children", "template").join("report.json"),
    )?)?;
    assert_eq!(report["summary"]["root_fragment"], false);
    let ranges = report["slots"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|slot| slot["kind"] == "children")
        .map(|slot| &slot["reads"])
        .collect::<Vec<_>>();
    assert_eq!(ranges, [&serde_json::json!([0]); 6]);
    assert!(report["summary"]["children_branches"].as_u64().unwrap() >= 2);
    let anonymous = |app: &App| {
        app.scene
            .nodes
            .iter()
            .filter(|n| matches!(n.text.as_str(), "prefix" | "anonymous"))
            .map(|n| n.id)
            .collect::<Vec<_>>()
    };
    let editors = |app: &App| {
        app.scene
            .nodes
            .iter()
            .filter(|n| n.kind == Kind::Input)
            .map(|n| n.id)
            .collect::<Vec<_>>()
    };
    let stable = apps.each_ref().map(anonymous);
    let mut previous = apps.each_ref().map(editors);
    for (label, tail) in [
        ("one", &["a"][..]),
        ("two", &["a", "b"]),
        ("swap", &["a", "b"]),
        ("one", &["a"]),
        ("empty", &[]),
        ("swap", &[]),
    ] {
        click(&mut apps, label)?;
        for (i, app) in apps.iter().enumerate() {
            assert_eq!(anonymous(app), stable[i]);
            let nodes = &app.scene.nodes;
            let prefix = nodes.iter().find(|n| n.text == "prefix").unwrap();
            let siblings = nodes
                .iter()
                .filter(|n| n.parent == prefix.parent)
                .skip(1)
                .map(|n| n.text.as_str());
            assert!(siblings.eq(tail.iter().copied()));
            let next = editors(app);
            if label == "swap" {
                assert_eq!(next[..2], [previous[i][1], previous[i][0]]);
                assert_ne!(next[2], previous[i][2]);
            } else {
                assert_eq!(next, previous[i]);
            }
            previous[i] = next;
        }
    }
    for action in ["duplicate", "one", "swap", "duplicate"] {
        click(&mut apps, action)?;
        let next = apps.each_ref().map(editors);
        for old in 0..3 {
            for new in 0..3 {
                assert_eq!(
                    previous[0][old] == next[0][new],
                    previous[1][old] == next[1][new]
                );
            }
        }
        previous = next;
    }
    Ok(())
}

#[test]
#[ignore = "requires packages built by scripts/check-compiler.sh"]
fn compiled_view_branch_history() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut apps = pair("lifecycle", &dir)?;
    for app in &mut apps {
        app.enable_tools();
    }
    for action in ["extra", "rename", "toggle", "toggle", "extra"] {
        click(&mut apps, action)?;
    }
    let live = apps[0].scene.scopes.as_ptr();
    for (key, name, label, extra) in [
        ("F10", "second", "old:second", true),
        ("F10", "second", "closed", false),
        ("F10", "second", "old:second", true),
        ("F10", "first", "old:first", true),
        ("F9", "second", "old:second", true),
        ("F9", "second", "closed", false),
        ("F8", "second", "old:second", false),
    ] {
        for app in &mut apps {
            assert!(app.debug_key(key)?);
        }
        parity(&mut apps)?;
        let nodes = &apps[0].scene.nodes;
        assert_eq!(nodes[1].attrs.id, name);
        assert!(nodes.iter().any(|n| n.text == label));
        assert_eq!(nodes.iter().any(|n| n.text == "extra row"), extra);
    }
    assert_eq!(apps[0].scene.scopes.as_ptr(), live);
    click(&mut apps, "extra")?;
    assert!(apps[0].scene.nodes.iter().any(|n| n.text == "extra row"));
    Ok(())
}

#[test]
#[ignore = "requires packages built by scripts/check-compiler.sh"]
fn compiled_view_branch_reload_and_secondary() -> Result<()> {
    use glui_bytecode::{Op, SlotKind};

    let dir = tempfile::tempdir()?;
    let mut app = mount("lifecycle", "template", &dir, None)?;
    app.activate(button(&app, "rename"))?;
    app.activate(button(&app, "extra"))?;
    let model = app.model.clone();
    let focus = button(&app, "rename");
    app.focused = Some(focus);
    let state = |a: &App| {
        (
            a.scene.nodes.as_ptr(),
            a.scene.scopes.as_ptr(),
            a.scene.derived.as_ptr(),
            a.scene_revision,
            a.next_id,
            a.focused,
        )
    };
    let before = state(&app);
    let mut bad = compiled("reload", "template")?;
    let derived = bad
        .program
        .slots
        .iter()
        .find(|s| s.kind == SlotKind::Derived && s.owner != 0)
        .unwrap();
    let function = &mut bad.program.functions[derived.function as usize];
    function.locations.truncate(1);
    function.code = vec![Op::Panic("reload trap".into())];
    let err = app.reload(bad).unwrap_err();
    assert!(format!("{err:#}").contains("reload trap"), "{err:#}");
    assert_eq!(state(&app), before);
    assert!(app.vm.same(&model, &app.model)?);
    assert!(app.scene.nodes.iter().any(|n| n.text == "old:second"));

    app.reload(compiled("reload", "template")?)?;
    assert!(app.vm.same(&model, &app.model)?);
    assert_ne!(button(&app, "rename"), focus);
    assert_eq!(app.focused, Some(button(&app, "rename")));
    fn labels(a: &App) -> [&str; 2] {
        [&a.scene.nodes[3].text, &a.scene.nodes[4].text]
    }
    assert_eq!(labels(&app), ["new:second"; 2]);
    assert!(app.scene.nodes.iter().any(|n| n.text == "extra row"));

    let before = state(&app);
    let failed = app.secondary::<()>("child", |child| {
        assert_eq!(labels(child), ["new:first"; 2]);
        anyhow::bail!("window creation failed")
    });
    assert!(matches!(failed, Err(e) if e.to_string() == "window creation failed"));
    assert_eq!(state(&app), before);
    let (mut child, ()) = app.secondary("child", |_| Ok(()))?;
    assert_eq!(labels(&child), ["new:first"; 2]);
    assert!(!child.scene.nodes.iter().any(|n| n.text == "extra row"));
    child.activate(button(&child, "toggle"))?;
    assert!(child.scene.nodes.iter().any(|n| n.text == "closed"));
    assert_eq!(labels(&app), ["new:second"; 2]);
    app.activate(button(&app, "extra"))?;
    assert!(!app.scene.nodes.iter().any(|n| n.text == "extra row"));
    child.activate(button(&child, "toggle"))?;
    assert_eq!(labels(&child), ["new:first"; 2]);
    Ok(())
}

// The semantic sequence is independent of lowering. Keep deterministic work
// expectations separate, excluding timings and compiler-local site/slot IDs.
#[test]
#[ignore = "requires packages built by scripts/check-compiler.sh"]
fn compiled_view_workload() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut apps = pair("workload", &dir)?;
    let files = [apps[0].attach_trace()?, apps[1].attach_trace()?];
    for app in &mut apps {
        app.painter.set_profile(FrameProfile::enabled());
    }
    let messages = [
        "Frame",
        "ToggleMenu",
        "Filter",
        "Search",
        "ScrollSameFirst",
        "ScrollNextFirst",
        "Frame",
        "Filter",
        "ToggleMenu",
    ];
    for message in messages {
        click(&mut apps, message)?;
        let scene = &apps[0].scene;
        assert!(!scene.nodes[0].attrs.decorations);
        let has = |text: &str| scene.nodes.iter().any(|n| n.text == text);
        let model = &apps[0].model;
        assert_eq!(has("menu"), matches!(model.field(1)?, Value::Bool(true)));
        assert_eq!(has("row:2"), matches!(model.field(2)?, Value::Int(0)));
        assert!(has(&format!("search:{}", model.field(3)?.text()?)));
        let Value::Int(angle) = model.field(0)? else {
            unreachable!()
        };
        assert!(has(&format!("angle:{angle}")));
        let Value::Int(window) = model.field(4)? else {
            unreachable!()
        };
        let items = scene
            .nodes
            .iter()
            .filter_map(|n| n.text.strip_prefix("item:"))
            .collect::<Vec<_>>();
        assert_eq!(items, if *window < 10 { ["1", "2"] } else { ["2", "3"] });
    }
    for (mode, file) in ["template", "fragment"].into_iter().zip(files) {
        check_workload(mode, &messages, file)?;
    }
    Ok(())
}

fn check_workload(mode: &str, messages: &[&str], file: tempfile::NamedTempFile) -> Result<()> {
    let report: Json = serde_json::from_slice(&std::fs::read(
        fixture("workload", mode).join("report.json"),
    )?)?;
    let trace = std::fs::read_to_string(file.path())?;
    assert_eq!(trace.lines().count(), messages.len());
    println!("{mode}: {}", report["summary"]);
    assert_eq!(report["summary"]["root_fragment"], mode == "fragment");
    for (i, (message, line)) in messages.iter().zip(trace.lines()).enumerate() {
        let turn: Json = serde_json::from_str(line)?;
        assert_eq!(turn["turn"], i + 1);
        let executed = turn["executed_slots"]
            .as_array()
            .unwrap()
            .iter()
            .map(|id| {
                report["slots"][id.as_u64().unwrap() as usize]["kind"]
                    .as_str()
                    .unwrap()
            })
            .collect::<Vec<_>>();
        let changed = turn["changed_targets"]
            .as_array()
            .unwrap()
            .iter()
            .map(|target| target.as_str().unwrap().split_once('@').unwrap().0)
            .collect::<Vec<_>>();
        let work = [
            "fragment_nodes",
            "rows_created",
            "rows_reused",
            "rows_removed",
        ]
        .map(|key| turn[key].as_u64().unwrap());
        println!(
            "{mode} {message}: fields={} executed={executed:?} changed={changed:?} nodes/created/reused/removed={work:?}",
            turn["changed_fields"]
        );
        assert_eq!(turn["scheduled_slots"], turn["executed_slots"]);
        let field = [0, 1, 2, 3, 4, 4, 0, 2, 1][i];
        let tracked = report["slots"].as_array().unwrap().iter().any(|slot| {
            slot["reads"]
                .as_array()
                .is_some_and(|reads| reads.iter().any(|r| r == field))
        });
        assert_eq!(
            turn["changed_fields"],
            if tracked {
                serde_json::json!([field])
            } else {
                serde_json::json!([])
            }
        );
        if mode == "template" {
            assert!(tracked);
            let (kinds, targets, counts): (&[&str], &[&str], _) = match *message {
                "Frame" => (&["children"], &["Fragment"], [1, 0, 0, 0]),
                "ToggleMenu" => (&["children"], &["Fragment"], [u64::from(i == 1), 0, 0, 0]),
                "Search" => (&["label"], &["Label"], [0; 4]),
                "Filter" => (
                    &["derived", "keyed"],
                    &["Fragment"],
                    if i == 2 { [1, 0, 3, 1] } else { [2, 1, 3, 0] },
                ),
                "ScrollSameFirst" => (&["derived"], &[], [0; 4]),
                "ScrollNextFirst" => (
                    &["derived", "derived", "keyed"],
                    &["Fragment"],
                    [2, 1, 1, 1],
                ),
                _ => unreachable!(),
            };
            assert_eq!(executed, kinds, "{message}");
            assert_eq!(changed, targets, "{message}");
            assert_eq!(work, counts, "{message}");
            assert_eq!(
                turn["scheduled_derived"].as_array().unwrap().len(),
                kinds.iter().filter(|&&kind| kind == "derived").count()
            );
            assert_eq!(
                turn["derived_equal_cutoffs"],
                usize::from(*message == "ScrollSameFirst")
            );
            continue;
        }
        assert_eq!(executed, ["fragment"]);
        if *message == "ScrollSameFirst" {
            assert!(changed.is_empty());
        } else {
            assert_eq!(changed, ["Fragment"]);
        }
        assert_eq!(
            work,
            [
                [17, 0, 6, 0],
                [18, 0, 6, 0],
                [18, 0, 5, 1],
                [18, 0, 5, 0],
                [18, 0, 5, 0],
                [19, 1, 4, 1],
                [18, 0, 5, 0],
                [19, 1, 5, 0],
                [17, 0, 6, 0],
            ][i]
        );
    }
    Ok(())
}

fn decorate(node: Value, key: &str, value: &str) -> Value {
    let attr = variant(
        Attribute::Attribute as u16,
        vec![Value::string(key), Value::string(value)],
    );
    variant(ViewTag::Decorated as u16, vec![node, attr])
}

fn container(tag: ViewTag, children: Vec<Value>) -> Value {
    variant(tag as u16, vec![list(children)])
}

#[test]
fn dashboard_transitions() {
    run_dashboard(true);
}

#[test]
#[ignore = "release FrameProfile harness without interleaved reference paints"]
fn profile_dashboard() {
    run_dashboard(false);
}

fn run_dashboard(parity: bool) {
    use crate::app::{FrameProfile, Stage::*};
    let mut program = runtime().0.program().clone();
    program.functions[1].code = vec![Op::Closure(1, 2, vec![0, 1]), Op::Return(1)];
    let row = &mut program.functions[2];
    row.arity = 2;
    row.registers = 6;
    row.code.clear();
    for i in 0..4 {
        let r = i + 2;
        row.code.extend([
            Op::Field(r, 0, i),
            Op::MakeVariant(r, ViewTag::Text as u16, vec![r]),
            Op::MakeVariant(r, ViewTag::Styled as u16, vec![r, 1]),
        ]);
    }
    row.code.extend([
        Op::List(0, vec![2, 3, 4, 5], None),
        Op::MakeVariant(0, ViewTag::Row as u16, vec![0]),
        Op::Return(0),
    ]);
    let mut vm = Vm::new(program).unwrap();
    let style = list(vec![variant(Utility::Gap as u16, vec![Value::Int(4)])]);
    let rows: Vec<_> = (0..1000)
        .map(|i| {
            let cells = variant(
                TUPLE,
                vec![
                    Value::string(format!("Project {i}")),
                    Value::string(format!("Owner {}", i % 60)),
                    Value::string(format!("${}", i * 13)),
                    Value::string(if i % 2 == 0 { "Active" } else { "Paused" }),
                ],
            );
            let render = vm.call(1, &[&cells, &style]).unwrap();
            variant(TUPLE, vec![Value::Int(i), render])
        })
        .collect();
    let profile = FrameProfile::enabled();
    let mut painter = Painter::default();
    painter.set_profile(profile.clone());
    let layout = fragment_layout();
    let mut scene = Scene {
        scopes: fragment_scopes(0),
        ..Default::default()
    };
    let mut next = 1;
    for (name, skip) in [
        ("mount", 0),
        ("hide", 1000),
        ("restore", 0),
        ("quarter", 250),
        ("refill", 0),
        ("away", 1000),
        ("back", 0),
        ("toolbar", 0),
        ("remove", 0),
    ] {
        vm.begin();
        let text = |s: &str| variant(ViewTag::Text as u16, vec![Value::string(s)]);
        let toolbar = container(
            ViewTag::Row,
            if name == "toolbar" {
                vec![text("Tools")]
            } else {
                vec![]
            },
        );
        let page = if name == "away" {
            text("Settings")
        } else {
            container(ViewTag::Keyed, rows[skip..].to_vec())
        };
        let view = container(ViewTag::Column, vec![toolbar, page]);
        let mut budget = Budget::new(0, 0).unwrap();
        budget.profile = profile.clone();
        let fragment = profile.enter(Fragment);
        let plan = crate::app::fragment::Fragment::plan(
            &mut vm,
            &mut next,
            &scene.nodes,
            scene.own_range(SiteRef::root(0)),
            None,
            FragmentShape::Node,
            &view,
            &mut budget,
            None,
        )
        .unwrap();
        drop(fragment);
        let commit = profile.enter(SceneCommit);
        if plan.commit(SiteRef::root(0), &layout, &mut scene, &mut painter) {
            scene.reindex();
            painter.structure_changed(&scene);
        }
        drop(commit);
        let mut target = anyrender::Scene::new();
        let encode = profile.enter(SceneEncode);
        painter.paint(&scene, &mut target, (1280, 800), 1., None, None, None);
        drop(encode);
        let c = profile.take();
        println!(
            "{name} {:?} {} {}",
            [
                RowEval,
                Fragment,
                SceneCommit,
                Style,
                Taffy,
                Geometry,
                SceneEncode,
                Layout
            ]
            .map(|s| c.us(s)),
            c.nodes_styled,
            c.text_shaped
        );
        if matches!(name, "toolbar" | "remove") {
            assert!(c.nodes_styled <= 1 && painter.refresh_visits() <= 1);
        }
        if matches!(name, "restore" | "refill" | "back") {
            assert_eq!(c.text_shaped, 0);
        }
        if parity {
            painter.assert_fresh(&scene, (1280, 800), 1.);
        }
    }
}

fn resolved(scene: &Scene) -> Vec<crate::app::style::Resolved> {
    let mut styles = Vec::new();
    for node in &scene.nodes {
        styles.push(
            node.style
                .resolve(node.parent.map(|p| &styles[p]), 0, 640., false),
        );
    }
    styles
}

// Use stable parent IDs, not preorder offsets. Count equal names independently
// of their positions so inserting an unrelated sibling cannot affect a match.
#[derive(PartialEq, Eq, Hash, Debug)]
enum Slot {
    Named(String, usize),
    Other(Identity),
}

type Ids = HashMap<(Option<NodeId>, Slot), (Kind, NodeId)>;

fn check_scene(scene: &Scene, prior: &Ids, first_new: NodeId, step: usize) -> Ids {
    assert_eq!(scene.index.len(), scene.nodes.len());
    assert_eq!(scene.own_range(SiteRef::root(0)), 0..scene.nodes.len());
    let mut ids = Ids::new();
    let mut ancestors = Vec::new();
    let mut occurrences = HashMap::new();
    for (i, node) in scene.nodes.iter().enumerate() {
        assert_eq!(scene.index.get(&node.id), Some(&i));
        assert_eq!(node.parent.is_none(), i == 0);
        while ancestors.last().copied() != node.parent {
            let closed: usize = ancestors
                .pop()
                .expect("parent must be an earlier, open ancestor");
            if let Some(row) = &scene.nodes[closed].render {
                row.assert_range(&scene.nodes[closed..i]);
            }
        }
        ancestors.push(i);
        let parent = node.parent.map(|p| scene.nodes[p].id);
        let slot = if matches!(node.identity, Identity::Position(_)) && !node.attrs.id.is_empty() {
            let count = occurrences.entry((parent, &node.attrs.id)).or_insert(0);
            *count += 1;
            Slot::Named(node.attrs.id.clone(), *count)
        } else {
            Slot::Other(node.identity.clone())
        };
        let key = (parent, slot);
        match prior.get(&key) {
            Some(&(kind, id)) if kind == node.kind => {
                assert_eq!(node.id, id, "step {step}: {key:?}")
            }
            _ => assert!(node.id >= first_new, "recycled ID at step {step}: {key:?}"),
        }
        assert!(ids.insert(key, (node.kind, node.id)).is_none());
    }
    for i in ancestors {
        if let Some(row) = &scene.nodes[i].render {
            row.assert_range(&scene.nodes[i..]);
        }
    }
    ids
}

#[test]
fn fuzz_incremental_fragments_against_fresh_mounts() {
    let mut seed = Seed(0xa45e_0019);
    let mut program = runtime().0.program().clone();
    // Capture a whole row so some renders change while neighbors remain reusable.
    program.functions[1].code = vec![Op::Closure(1, 2, vec![0]), Op::Return(1)];
    program.functions[2].arity = 1;
    program.functions[2].code = vec![Op::Return(0)];
    let mut vm = Vm::new(program).unwrap();
    let handler = vm.call(0, &[]).unwrap();
    let layout = fragment_layout();
    let mut scene = Scene::default();
    let mut painter = Painter::default();
    let mut next = 1;
    let mut ids = Ids::new();
    let mut keys = vec![0, 1, 2];
    let mut revisions = [0; 10];
    let mut names = ["a", "b", "dup", "dup", "", "rows"];
    let mut input = true;
    let mut expanded = true;
    for step in 0..200 {
        vm.begin();
        let key = seed.below(revisions.len());
        match seed.below(9) {
            0 => keys.clear(),
            1 if !keys.is_empty() => {
                keys.remove(seed.below(keys.len()));
            }
            2 => keys.reverse(),
            3 => {
                let len = names.len();
                names.swap(seed.below(len), seed.below(len));
            }
            4 => input = !input,
            5 => expanded = !expanded,
            6 => {
                let name = names
                    .iter_mut()
                    .find(|n| matches!(**n, "a" | "renamed"))
                    .unwrap();
                *name = if *name == "a" { "renamed" } else { "a" };
            }
            _ => {
                if !keys.contains(&key) {
                    keys.insert(seed.below(keys.len() + 1), key);
                }
                revisions[key] += 1;
            }
        }
        let mut children = Vec::new();
        for (pos, &name) in names.iter().enumerate() {
            let child = match name {
                "rows" => {
                    let mut rows = Vec::new();
                    for &k in &keys {
                        let label = variant(
                            ViewTag::Text as u16,
                            vec![Value::string(format!("{k}:{}", revisions[k]))],
                        );
                        let row =
                            container(ViewTag::Column, vec![container(ViewTag::Row, vec![label])]);
                        let renderer = vm.call(1, &[&row, &Value::Int(0)]).unwrap();
                        rows.push(variant(
                            TUPLE,
                            vec![Value::string(format!("k{k}")), renderer],
                        ));
                    }
                    container(ViewTag::Keyed, rows)
                }
                "b" if input => variant(
                    ViewTag::Input as u16,
                    vec![
                        Value::string("界"),
                        Value::string(format!("hint {step}")),
                        handler.clone(),
                        Value::Int(step),
                    ],
                ),
                "" => container(
                    ViewTag::Row,
                    if expanded {
                        vec![container(ViewTag::Column, vec![])]
                    } else {
                        vec![]
                    },
                ),
                _ => decorate(
                    variant(ViewTag::Text as u16, vec![Value::string("界e\u{301}")]),
                    "spans",
                    "v1;3,b;3,i",
                ),
            };
            let style = variant(
                Utility::Gap as u16,
                vec![Value::Int((pos + keys.len()) as i64)],
            );
            let styled = variant(ViewTag::Styled as u16, vec![child, list(vec![style])]);
            children.push(if name.is_empty() {
                styled
            } else {
                decorate(styled, "id", name)
            });
        }
        let value = container(ViewTag::Column, children);
        let first_new = next;
        let mut budget = Budget::new(0, 0).unwrap();
        let plan = Fragment::plan(
            &mut vm,
            &mut next,
            &scene.nodes,
            0..scene.nodes.len(),
            None,
            FragmentShape::Node,
            &value,
            &mut budget,
            None,
        )
        .unwrap();
        if step == 0 {
            plan.mount(&mut scene.nodes);
            scene.scopes = fragment_scopes(scene.nodes.len());
        } else {
            plan.commit(SiteRef::root(0), &layout, &mut scene, &mut painter);
        }
        scene.reindex();
        ids = check_scene(&scene, &ids, first_new, step as usize);
        assert_eq!(budget.bytes(), retained_size(&scene.nodes));
        let mut fresh = Scene::default();
        let mut rebuilt = Budget::new(0, 0).unwrap();
        Fragment::plan(
            &mut vm,
            &mut 1,
            &[],
            0..0,
            None,
            FragmentShape::Node,
            &value,
            &mut rebuilt,
            None,
        )
        .unwrap()
        .mount(&mut fresh.nodes);
        fresh.scopes = fragment_scopes(fresh.nodes.len());
        fresh.reindex();
        assert_eq!(budget.bytes(), rebuilt.bytes());
        assert_eq!(scene.nodes.len(), fresh.nodes.len());
        assert_eq!(resolved(&scene), resolved(&fresh));
        for (a, b) in scene.nodes.iter().zip(&fresh.nodes) {
            assert_eq!(
                (a.parent, a.kind, &a.identity, &a.text, &a.placeholder),
                (b.parent, b.kind, &b.identity, &b.text, &b.placeholder)
            );
            assert!(a.style == b.style && a.attrs == b.attrs);
            assert_eq!(
                (a.click.is_some(), a.input.is_some()),
                (b.click.is_some(), b.input.is_some())
            );
        }
    }
}
