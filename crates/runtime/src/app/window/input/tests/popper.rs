use super::*;
use crate::app::{access, budget::Budget, paint::tests::node};
use anyrender::ImageRenderer;
use anyrender_vello_cpu::VelloCpuImageRenderer;
use kurbo::{Rect, Vec2};

fn pixel(app: &mut App) -> [u8; 3] {
    let mut renderer = VelloCpuImageRenderer::new(300, 240);
    let mut pixels = Vec::new();
    renderer.reset();
    renderer.render_to_vec(
        |target| {
            app.painter
                .paint(&app.scene, target, app.size, 1., None, app.focused, None)
        },
        &mut pixels,
    );
    let index = 4 * (110 * 300 + 40);
    [pixels[index], pixels[index + 1], pixels[index + 2]]
}

#[test]
fn parent_popup_escapes_clip_and_scroll_updates_every_consumer() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut app = editor_app(dir.path())?;
    app.size = (300, 240);
    app.scene.nodes = vec![
        node(0, Kind::Column, None, &[]),
        node(
            1,
            Kind::Column,
            Some(0),
            &[
                ("position", 1),
                ("left", 0),
                ("top", 0),
                ("width", 100),
                ("height", 100),
                ("overflow", 2),
                ("start", 0),
            ],
        ),
        node(2, Kind::Column, Some(1), &[("width", 100), ("height", 60)]),
        node(3, Kind::Column, Some(1), &[("width", 40), ("height", 30)]),
        node(4, Kind::Column, Some(3), &[("width", 60), ("height", 30)]),
        node(
            5,
            Kind::Button,
            Some(4),
            &[("width", 60), ("height", 30), ("background", 0xff0000)],
        ),
        node(6, Kind::Column, Some(1), &[("width", 100), ("height", 300)]),
        node(
            7,
            Kind::Button,
            Some(0),
            &[
                ("position", 1),
                ("left", 160),
                ("top", 10),
                ("width", 60),
                ("height", 30),
            ],
        ),
    ];
    app.scene.nodes[4].attrs.set(
        "anchor",
        "bottom,start,8,8,true,true,parent",
        &mut Budget::new(0, 0)?,
    )?;
    app.scene.nodes[4].attrs.tab_index = 0;
    app.scene.nodes[0].attrs.direction = "ltr".into();
    app.scene.reindex();
    app.painter.structure_changed(&app.scene);
    let mut input = Input::headless();
    input.focus_headless(&mut app, Some(5))?;
    assert_eq!(app.focused, Some(5));
    assert_eq!(
        app.painter.visible_rect(5),
        Some(Rect::new(30., 98., 90., 128.))
    );
    assert_eq!(app.painter.hit(40., 110.), Some(5));
    assert_eq!(pixel(&mut app), [255, 0, 0]);
    assert!(access::action_target(&app, 5, accesskit::Action::Click).is_some());
    assert!(access::snapshot(&app).nodes.iter().any(|(id, _)| id.0 == 5));
    let runs = app.painter.layout_runs;
    assert!(app.painter.access_scroll_by(1, Vec2::new(0., 10.75)));
    assert_eq!(app.painter.visible_rect(5).unwrap().y0, 87.);
    assert!(app.painter.scroll_at(10., 20., 10.));
    assert_eq!(app.painter.visible_rect(5).unwrap().y0, 77.);
    assert!(app.painter.scroll_to(1, 0, 89));
    assert_eq!(app.painter.visible_rect(5).unwrap().y0, 9.);
    input.hit_hover(&mut app, Some(Position::new(40., 15.)));
    assert_eq!(app.hovered, Some(5));
    assert!(app.painter.scroll_to(1, 0, 90));
    assert_eq!(app.painter.layout_runs, runs);
    assert!(app.painter.anchor_diagnostics().is_empty());
    assert_ne!(app.painter.hit(40., 15.), Some(5));
    assert_eq!(pixel(&mut app), [255; 3]);
    input.settle_headless(&mut app)?;
    assert_eq!(app.focused, Some(7));
    assert_ne!(app.hovered, Some(5));
    let tree = access::snapshot(&app);
    for id in [4, 5] {
        assert!(app.painter.is_overlay_hidden(id));
        assert_eq!(app.painter.visible_rect(id), None);
        assert!(!focus::can_focus(&app.scene, &app.painter, id));
        assert!(input.focus_headless(&mut app, Some(id)).is_err());
        assert!(!tree.nodes.iter().any(|(key, _)| key.0 == id));
        assert!(access::action_target(&app, id, accesskit::Action::Focus).is_none());
    }
    assert!(access::action_target(&app, 5, accesskit::Action::Click).is_none());
    assert_eq!(focus::tab(&app.scene, &app.painter, None, false), Some(7));
    assert!(app.painter.scroll_to(1, 0, 0));
    assert!(!app.painter.is_overlay_hidden(5));
    assert_eq!(app.painter.hit(40., 110.), Some(5));
    assert_eq!(app.painter.layout_runs, runs);
    Ok(())
}
