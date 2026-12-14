use super::*;
use crate::app::{access, budget::Budget, paint::tests::node};
use anyrender::ImageRenderer;
use anyrender_vello_cpu::VelloCpuImageRenderer;
use kurbo::{Rect, Vec2};

fn pixel(app: &mut App) -> [u8; 3] {
    sample(app, 40, 110)
}

fn sample(app: &mut App, x: usize, y: usize) -> [u8; 3] {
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
    let index = 4 * (y * 300 + x);
    [pixels[index], pixels[index + 1], pixels[index + 2]]
}

#[test]
fn layered_subtrees_share_paint_and_hit_order_but_not_tab_order() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut app = editor_app(dir.path())?;
    app.size = (300, 240);
    let full = [
        ("position", 1),
        ("left", 0),
        ("top", 0),
        ("width", 300),
        ("height", 240),
    ];
    let mut nodes = vec![
        node(0, Kind::Column, None, &[]),
        node(1, Kind::Column, Some(0), &full),
        node(
            2,
            Kind::Button,
            Some(1),
            &[
                ("position", 1),
                ("left", 0),
                ("top", 0),
                ("width", 300),
                ("height", 240),
                ("background", 0x0000ff),
            ],
        ),
        node(
            3,
            Kind::Column,
            Some(1),
            &[
                ("position", 1),
                ("left", 20),
                ("top", 60),
                ("width", 100),
                ("height", 30),
                ("overflow", 1),
                ("opacity", 60),
            ],
        ),
        node(
            4,
            Kind::Column,
            Some(3),
            &[("width", 100), ("height", 30), ("overflow", 2)],
        ),
        // Earlier tooltip, later listbox. Both paints come from descendants.
        node(
            5,
            Kind::Column,
            Some(4),
            &[("width", 40), ("height", 30), ("overflow", 1)],
        ),
        node(
            6,
            Kind::Button,
            Some(5),
            &[("width", 40), ("height", 30), ("background", 0x00ff00)],
        ),
        node(
            7,
            Kind::Column,
            Some(4),
            &[
                ("width", 90),
                ("height", 30),
                ("overflow", 1),
                ("opacity", 60),
            ],
        ),
        node(
            8,
            Kind::Button,
            Some(7),
            &[("width", 90), ("height", 30), ("background", 0xff0000)],
        ),
        node(
            9,
            Kind::Button,
            Some(0),
            &[
                ("position", 1),
                ("left", 0),
                ("top", 0),
                ("width", 300),
                ("height", 240),
                ("background", 0xffff00),
            ],
        ),
        node(10, Kind::Button, Some(9), &[("width", 30), ("height", 20)]),
        node(11, Kind::Button, Some(9), &[("width", 30), ("height", 20)]),
    ];
    nodes[9].attrs.role = "listbox".into();
    for (i, role) in [
        (5, "tooltip"),
        (7, "listbox"),
        (10, "tooltip"),
        (11, "listbox"),
    ] {
        nodes[i].attrs.role = role.into();
        nodes[i].attrs.set(
            "anchor",
            "bottom,start,8,8,true,true,parent",
            &mut Budget::new(0, 0)?,
        )?;
    }
    nodes[7].attrs.tab_index = -1;
    app.scene.nodes = nodes;
    for modal in [false, true] {
        app.scene.nodes[1].attrs.modal = modal;
        app.scene.reindex();
        app.painter.structure_changed(&app.scene);
        assert_eq!(sample(&mut app, 40, 110), [0, 255, 0]);
        assert_eq!(app.painter.hit(40., 110.), Some(6));
        assert_eq!(app.painter.hit_node(40., 110.), Some(6));
        assert_eq!(app.painter.hit(90., 110.), Some(8));
        let [r, g, b] = sample(&mut app, 90, 110);
        assert!(
            r >= 150
                && if modal {
                    g == 0 && b >= 100
                } else {
                    g >= 100 && b == 0
                }
        );
        assert_eq!(
            focus::tab(&app.scene, &app.painter, Some(6), false),
            Some(8)
        );
        assert_eq!(focus::tab(&app.scene, &app.painter, Some(8), true), Some(6));
    }
    assert_eq!(sample(&mut app, 180, 110), [0, 0, 255]);
    assert_eq!(app.painter.hit_node(180., 110.), Some(2));
    assert_eq!(app.painter.hit(180., 110.), Some(2));
    let tree = access::snapshot(&app);
    for id in [5, 6, 7, 8] {
        assert!(tree.nodes.iter().any(|(key, _)| key.0 == id));
    }
    for id in [6, 8] {
        assert!(focus::can_focus(&app.scene, &app.painter, id));
        assert!(access::action_target(&app, id, accesskit::Action::Click).is_some());
    }
    for id in [10, 11] {
        assert!(app.painter.is_overlay_hidden(id));
        assert!(app.painter.visible_rect(id).is_none());
        assert!(!tree.nodes.iter().any(|(key, _)| key.0 == id));
    }
    Ok(())
}

#[test]
#[ignore = "requires the SDK fixture built by scripts/check-compiler.sh"]
fn compiled_overlay_widgets() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let bytes = std::fs::read(std::env::var_os("GLUI_OVERLAY_FIXTURE").unwrap())?;
    let package = glui_bytecode::Package::decode(&bytes).map_err(anyhow::Error::msg)?;
    let effects = crate::app::Effects::at(&package.namespace, dir.path())?;
    let mut app = App::new(package, None, 1, effects, "test", None)?;
    app.size = (300, 240);
    app.painter.prepare(&app.scene, app.size, 1.);
    let find = |name: &str| {
        app.scene
            .nodes
            .iter()
            .find(|n| n.attrs.id == name || n.attrs.role == name)
            .unwrap()
            .id
    };
    let (card, trigger, list, hint, tip, option) = (
        find("card"),
        find("pick"),
        find("listbox"),
        find("hint"),
        find("tooltip"),
        find("pick-b"),
    );
    let rect = |id| app.painter.visible_rect(id).unwrap();
    assert_eq!(rect(list).width(), rect(trigger).width());
    assert_eq!(rect(list).width(), 180.);
    assert!(rect(list).height() >= 64.);
    assert_eq!(rect(list).y1 + 8., rect(trigger).y0);
    assert_eq!(rect(tip).y1 + 8., rect(hint).y0);
    assert!(rect(tip).y0 < rect(card).y0);
    let p = rect(tip).center();
    assert_eq!(app.painter.hit(p.x, p.y), Some(tip));
    assert!(focus::can_focus(&app.scene, &app.painter, option));
    app.dispatch(option, "pointer_down", "bubbled")?;
    assert_eq!(app.model.text()?, "bubbled");
    app.painter.prepare(&app.scene, app.size, 1.);
    assert!(app.painter.scroll_to(card, 0, 100));
    for id in [list, tip, option] {
        assert!(app.painter.is_overlay_hidden(id));
        assert!(app.painter.visible_rect(id).is_none());
    }
    Ok(())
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
    app.scene.nodes[5].attrs.a11y_live = Some(accesskit::Live::Assertive);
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
    assert!(
        access::snapshot(&app)
            .nodes
            .iter()
            .any(|(id, node)| { id.0 == 5 && node.live() == Some(accesskit::Live::Assertive) })
    );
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
