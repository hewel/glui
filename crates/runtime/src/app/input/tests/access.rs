use super::{Input, Result, editor_app};
use crate::app::events::LiveMode as Live;
use crate::app::smoke::semantic;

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
