use super::{Input, Result, editor_app};
use crate::app::events::LiveMode as Live;
use crate::app::smoke::semantic;
use crate::app::{
    App,
    access::snapshot,
    budget::{Budget, MAX_BYTES, retained_bytes},
};
use accesskit::{Action, HasPopup, Node, NodeId, Orientation, Role, Toggled, TreeUpdate};

fn set(app: &mut App, index: usize, key: &str, value: &str) -> Result<()> {
    let node = &mut app.scene.nodes[index];
    let mut budget = Budget::new(0, retained_bytes(node))?;
    node.attrs.set(key, value, &mut budget)
}

fn exposed(tree: &TreeUpdate, id: NodeId) -> &Node {
    &tree.nodes.iter().find(|(key, _)| *key == id).unwrap().1
}

#[test]
fn relations_resolve_forward_ids_and_preserve_order() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut app = editor_app(dir.path())?;
    set(&mut app, 0, "id", "root")?;
    set(
        &mut app,
        0,
        "a11y_labelled_by",
        "body missing title body root",
    )?;
    set(&mut app, 0, "a11y_described_by", "title title body")?;
    set(&mut app, 0, "a11y_controls", "body body")?;
    let tree = snapshot(&app);
    let root = exposed(&tree, NodeId(app.scene.nodes[0].id));
    let title = NodeId(app.scene.nodes[1].id);
    let body = NodeId(app.scene.nodes[2].id);
    assert_eq!(root.labelled_by(), &[body, title]);
    assert_eq!(root.described_by(), &[title, body]);
    assert_eq!(root.controls(), &[body]);
    Ok(())
}

#[test]
fn relations_ignore_duplicate_hidden_and_private_targets() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut app = editor_app(dir.path())?;
    let root = NodeId(app.scene.nodes[0].id);
    set(&mut app, 0, "a11y_labelled_by", "title body")?;
    set(&mut app, 2, "id", "title")?;
    assert!(exposed(&snapshot(&app), root).labelled_by().is_empty());
    set(&mut app, 2, "id", "body")?;
    set(&mut app, 1, "a11y_hidden", "true")?;
    set(&mut app, 2, "a11y_private", "true")?;
    assert!(exposed(&snapshot(&app), root).labelled_by().is_empty());
    set(&mut app, 1, "a11y_hidden", "false")?;
    set(&mut app, 2, "a11y_private", "false")?;
    set(&mut app, 1, "a11y_controls", "body")?;
    app.scene.modal = Some(1);
    let title = NodeId(app.scene.nodes[1].id);
    assert!(exposed(&snapshot(&app), title).controls().is_empty());
    Ok(())
}

#[test]
fn active_descendant_tracks_filtered_options() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut app = editor_app(dir.path())?;
    let list = NodeId(app.scene.nodes[0].id);
    let combo = NodeId(app.scene.nodes[1].id);
    let option = NodeId(app.scene.nodes[2].id);
    app.scene.nodes[1].parent = None;
    set(&mut app, 0, "id", "choices")?;
    set(&mut app, 0, "role", "listbox")?;
    set(&mut app, 0, "a11y_orientation", "vertical")?;
    set(&mut app, 0, "a11y_set_size", "8")?;
    set(&mut app, 0, "a11y_active_descendant", "body")?;
    set(&mut app, 1, "role", "combobox")?;
    set(&mut app, 1, "a11y_active_descendant", "body")?;
    set(&mut app, 2, "role", "option")?;
    set(&mut app, 2, "a11y_pos_in_set", "1")?;
    let tree = snapshot(&app);
    assert_eq!(exposed(&tree, combo).active_descendant(), None);
    assert_eq!(exposed(&tree, list).active_descendant(), Some(option));
    assert_eq!(
        exposed(&tree, list).orientation(),
        Some(Orientation::Vertical)
    );
    assert_eq!(exposed(&tree, list).size_of_set(), Some(8));
    assert_eq!(exposed(&tree, option).position_in_set(), Some(0));
    set(&mut app, 1, "a11y_controls", "choices")?;
    assert_eq!(
        exposed(&snapshot(&app), combo).active_descendant(),
        Some(option)
    );
    set(&mut app, 2, "a11y_hidden", "true")?;
    let tree = snapshot(&app);
    assert_eq!(exposed(&tree, combo).active_descendant(), None);
    assert_eq!(exposed(&tree, list).active_descendant(), None);
    Ok(())
}

#[test]
fn mixed_checkbox_and_pressed_button_export_toggled() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut app = editor_app(dir.path())?;
    let check = NodeId(app.scene.nodes[0].id);
    let button = NodeId(app.scene.nodes[1].id);
    set(&mut app, 1, "role", "button")?;
    for (role, value, expected) in [
        ("radio", "true", Toggled::True),
        ("checkbox", "mixed", Toggled::Mixed),
        ("switch", "false", Toggled::False),
    ] {
        set(&mut app, 0, "role", role)?;
        set(&mut app, 0, "checked", value)?;
        set(&mut app, 1, "pressed", value)?;
        let tree = snapshot(&app);
        assert_eq!(app.scene.nodes[0].attrs.checked, value == "true");
        assert_eq!(exposed(&tree, check).toggled(), Some(expected));
        assert_eq!(exposed(&tree, button).toggled(), Some(expected));
    }
    Ok(())
}

#[test]
fn editable_combobox_preserves_text_runs_and_edit_actions() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut app = editor_app(dir.path())?;
    let id = NodeId(app.scene.nodes[1].id);
    app.scene.nodes[1].text = "Paris".into();
    set(&mut app, 1, "role", "combobox")?;
    set(&mut app, 1, "a11y_expanded", "true")?;
    let tree = snapshot(&app);
    let combo = exposed(&tree, id);
    assert_eq!(combo.role(), Role::EditableComboBox);
    assert_eq!(combo.has_popup(), Some(HasPopup::Listbox));
    assert_eq!(combo.is_expanded(), Some(true));
    assert_eq!(combo.value(), Some("Paris"));
    let run = combo.text_selection().unwrap().focus.node;
    assert!(combo.children().contains(&run));
    assert_eq!(exposed(&tree, run).role(), Role::TextRun);
    assert_eq!(exposed(&tree, run).value(), Some("Paris"));
    for action in [
        Action::SetTextSelection,
        Action::ReplaceSelectedText,
        Action::SetValue,
    ] {
        assert!(combo.supports_action(action));
    }
    for (value, popup) in [
        ("none", None),
        ("menu", Some(HasPopup::Menu)),
        ("tree", Some(HasPopup::Tree)),
        ("grid", Some(HasPopup::Grid)),
        ("dialog", Some(HasPopup::Dialog)),
        ("listbox", Some(HasPopup::Listbox)),
    ] {
        set(&mut app, 1, "a11y_has_popup", value)?;
        assert_eq!(exposed(&snapshot(&app), id).has_popup(), popup);
    }
    Ok(())
}

#[test]
fn password_combobox_never_exports_text() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut app = editor_app(dir.path())?;
    let id = NodeId(app.scene.nodes[1].id);
    app.scene.nodes[1].text = "secret".into();
    set(&mut app, 1, "role", "combobox")?;
    set(&mut app, 1, "mode", "password")?;
    set(&mut app, 0, "a11y_described_by", "title")?;
    let tree = snapshot(&app);
    let secure = exposed(&tree, id);
    assert_eq!(secure.role(), Role::PasswordInput);
    assert_eq!(secure.value(), None);
    assert!(secure.text_selection().is_none());
    assert!(secure.children().is_empty());
    assert!(!secure.supports_action(Action::ReplaceSelectedText));
    assert!(
        exposed(&tree, NodeId(app.scene.nodes[0].id))
            .described_by()
            .is_empty()
    );
    set(&mut app, 1, "mode", "")?;
    set(&mut app, 1, "a11y_private", "true")?;
    assert!(!snapshot(&app).nodes.iter().any(|(key, _)| *key == id));
    Ok(())
}

#[test]
fn semantic_metadata_respects_retained_byte_budget() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut app = editor_app(dir.path())?;
    let node = &mut app.scene.nodes[0];
    let initial = retained_bytes(node);
    let mut budget = Budget::new(0, MAX_BYTES - 12)?;
    let keys = [
        "a11y_labelled_by",
        "a11y_described_by",
        "a11y_controls",
        "a11y_active_descendant",
    ];
    for key in keys {
        node.attrs.set(key, "abc", &mut budget)?;
    }
    assert_eq!(retained_bytes(node), initial + 12);
    assert!(
        node.attrs
            .set("a11y_controls", "abcd", &mut budget)
            .is_err()
    );
    assert_eq!(node.attrs.a11y_controls, "abc");
    for key in keys {
        node.attrs.set(key, "", &mut budget)?;
    }
    assert_eq!(retained_bytes(node), initial);
    assert_eq!(budget.bytes(), MAX_BYTES - 12);
    Ok(())
}

#[test]
fn smoke_matches_live_and_atomic_on_the_same_accessible_node() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut app = editor_app(dir.path())?;
    let mut input = Input::headless();
    let title = app.scene.nodes[1].id;
    input.focus_headless(&mut app, Some(title))?;
    semantic(
        &app,
        &input,
        "a11y_focused",
        "TextInput | Title | live=off | atomic=false",
    )?;
    app.scene.nodes[1].attrs.extra_mut().a11y_live = Some(Live::Polite);
    app.scene.nodes[2].attrs.extra_mut().a11y_live = Some(Live::Assertive);
    app.scene.nodes[2].attrs.extra_mut().a11y_atomic = Some(true);
    semantic(
        &app,
        &input,
        "a11y_focused",
        "TextInput | Title | live=polite | atomic=false",
    )?;
    semantic(
        &app,
        &input,
        "a11y",
        "MultilineTextInput | Body | live=assertive | atomic=true",
    )?;
    for field in ["live=off", "atomic=true", "live=urgent", "atomic=yes"] {
        let arg = format!("TextInput | Title | {field}");
        assert!(semantic(&app, &input, "a11y", &arg).is_err());
    }
    app.scene.nodes[2].attrs.extra_mut().a11y_live = Some(Live::Off);
    semantic(
        &app,
        &input,
        "a11y",
        "MultilineTextInput | Body | live=off | atomic=true",
    )
}
