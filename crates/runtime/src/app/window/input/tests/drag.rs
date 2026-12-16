use super::*;
use crate::app::{access, events::Handler, paint::tests::node};
use crate::time::Duration;
use anyrender::ImageRenderer;
use anyrender_vello_cpu::VelloCpuImageRenderer;
use kurbo::Vec2;
use winit::event::{FingerId, PointerKind};

const BOTTOM: Position = Position::new(50., 98.);

fn board(path: &std::path::Path, virtual_list: Option<bool>) -> Result<App> {
    let mut app = scroll_app(path, virtual_list.unwrap_or(false))?;
    let callback = app.vm.call(3, &[])?;
    let handler = |name: &str| Handler {
        name: name.into(),
        capture: false,
        callback: callback.clone(),
    };
    let mut nodes = vec![
        node(0, Kind::Column, None, &[("start", 0), ("overflow", 2)]),
        node(
            1,
            Kind::Column,
            Some(0),
            &[
                ("width", 100),
                ("height", 100),
                ("start", 0),
                ("cross", 1),
                ("overflow", if virtual_list.is_some() { 1 } else { 2 }),
            ],
        ),
        node(
            2,
            Kind::Button,
            Some(1),
            &[("width", 60), ("height", 40), ("overflow", 1)],
        ),
        node(
            3,
            Kind::Column,
            Some(2),
            &[("width", 60), ("height", 40), ("background", 0xff0000)],
        ),
    ];
    nodes[2].attrs.extra_mut().drag_source = true;
    nodes[2].attrs.id = "card".into();
    if virtual_list.is_some() {
        nodes[1].attrs.handlers.push(handler("wheel"));
    }
    for id in 4..9 {
        let mut row = node(
            id,
            Kind::Button,
            Some(1),
            &[("width", 200), ("height", 40), ("background", 0x0000ff)],
        );
        row.attrs.handlers.push(handler("drop"));
        if id == 5 {
            row.attrs.handlers.push(handler("drop_leave"));
        }
        if id == 7 {
            row.attrs.handlers.push(handler("drop_enter"));
        }
        nodes.push(row);
    }
    // A native outer scroller makes dual ownership of virtual deltas observable.
    if virtual_list.is_some() {
        nodes.push(node(9, Kind::Column, Some(0), &[("height", 100)]));
    }
    app.scene.nodes = nodes;
    app.scene.reindex();
    app.painter.structure_changed(&app.scene);
    prepare_pointer(&mut app, None, true);
    Ok(app)
}

fn grab(app: &mut App, finger: Option<FingerId>) -> Result<Input> {
    let mut input = Input::headless();
    input.pointer_button(
        app,
        None,
        MouseButton::Left,
        Position::new(10., 10.),
        ElementState::Pressed,
        finger,
    )?;
    input.settle_headless(app)?;
    input.pointer_move(app, Position::new(14., 10.), 1., finger)?;
    assert!(app.painter.drag_ghost.is_none());
    input.pointer_move(app, BOTTOM, 1., finger)?;
    Ok(input)
}

fn pixel(app: &mut App, x: usize, y: usize) -> [u8; 3] {
    let mut renderer = VelloCpuImageRenderer::new(100, 100);
    let mut pixels = Vec::new();
    renderer.reset();
    renderer.render_to_vec(
        |target| {
            app.painter.paint(
                &app.scene,
                target,
                app.size,
                1.,
                app.hovered,
                app.focused,
                app.pressed,
            )
        },
        &mut pixels,
    );
    let i = (y * 100 + x) * 4;
    pixels[i..i + 3].try_into().unwrap()
}

#[test]
fn ghost_is_paint_only_and_keeps_its_grab_offset_when_culled() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut app = board(dir.path(), None)?;
    app.scene.nodes[1].attrs.modal = true;
    app.scene.nodes[5].attrs.extra_mut().role = "tooltip".into();
    app.scene.reindex();
    app.painter.structure_changed(&app.scene);
    prepare_pointer(&mut app, None, true);
    let runs = app.painter.layout_runs;
    let ids = |app: &App| {
        access::snapshot(app)
            .nodes
            .into_iter()
            .map(|(id, _)| id)
            .collect::<Vec<_>>()
    };
    let before = ids(&app);
    let mut input = grab(&mut app, None)?;
    assert_eq!(app.focused, Some(2));
    assert_eq!(input.pointer.pressed[0].drop_target, Some(5));
    assert_eq!(app.painter.hit(50., 98.), Some(5));
    let [r, g, b] = pixel(&mut app, 40, 88);
    assert!(r > 200 && g == 0 && b > 0 && b < 55, "{r},{g},{b}");
    assert_eq!(pixel(&mut app, 39, 88), [0, 0, 255]);
    assert_eq!(ids(&app), before);
    input.pointer_move(&mut app, Position::new(51., 97.), 1., None)?;
    for _ in 0..8 {
        input.tick(&mut app, None, input.deadline().unwrap())?;
    }
    assert!(app.painter.visible_rect(2).is_none());
    assert!(pixel(&mut app, 51, 97)[0] > 200);
    assert_eq!(app.focused, Some(2));
    assert_eq!(app.painter.layout_runs, runs);
    input.end_drag(&mut app, false)?;
    assert!(app.model.text()?.ends_with(",card"));
    assert_eq!(pixel(&mut app, 51, 97), [0, 0, 255]);
    Ok(())
}

#[test]
fn stationary_drag_retargets_and_parks_in_all_four_directions() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut app = board(dir.path(), None)?;
    let mut input = grab(&mut app, None)?;
    let offset = |app: &App| app.painter.access_scroll(1).unwrap().0;
    let at = input.deadline().unwrap();
    assert!(!input.tick(&mut app, None, at - Duration::from_millis(1))?);
    assert!(input.tick(&mut app, None, at)?);
    assert_eq!(offset(&app).y, 8.);
    for _ in 0..2 {
        input.tick(&mut app, None, input.deadline().unwrap())?;
    }
    assert_eq!(input.pointer.pressed[0].drop_target, Some(6));
    assert!(app.model.text()?.starts_with("50,42,")); // leave row 5
    for _ in 0..5 {
        input.tick(&mut app, None, input.deadline().unwrap())?;
    }
    assert_eq!(input.pointer.pressed[0].drop_target, Some(7));
    assert!(app.model.text()?.starts_with("50,2,")); // enter row 7
    for (point, expected) in [
        (BOTTOM, Vec2::new(0., 140.)),
        (Position::new(98., 50.), Vec2::new(100., 140.)),
        (Position::new(2., 50.), Vec2::new(0., 140.)),
        (Position::new(50., 2.), Vec2::ZERO),
    ] {
        input.pointer_move(&mut app, point, 1., None)?;
        for _ in 0..50 {
            let Some(at) = input.deadline() else { break };
            input.tick(&mut app, None, at)?;
        }
        assert!(input.deadline().is_none());
        assert_eq!(offset(&app), expected);
        input.settle_headless(&mut app)?;
        assert!(input.deadline().is_none());
    }
    app.painter.access_scroll_by(1, Vec2::new(0., 20.));
    input.settle_headless(&mut app)?;
    assert!(input.tick(&mut app, None, input.deadline().unwrap())?);
    assert!(offset(&app).y < 20.);
    Ok(())
}

#[test]
fn virtual_wheel_owns_deltas_and_declining_at_bounds_parks() -> Result<()> {
    let dir = tempfile::tempdir()?;
    for stop in [true, false] {
        let mut app = board(dir.path(), Some(stop))?;
        let mut input = grab(&mut app, None)?;
        if !stop {
            input.pointer_move(&mut app, Position::new(50., 2.), 1., None)?;
        }
        input.tick(&mut app, None, input.deadline().unwrap())?;
        assert_eq!(app.model.text()?, if stop { "0,8" } else { "0,-8" });
        assert_eq!(app.painter.access_scroll(0).unwrap().0, Vec2::ZERO);
        assert_eq!(input.deadline().is_some(), stop);
    }
    Ok(())
}

#[test]
fn fractional_motion_survives_rounding_and_opt_out_only_hides_preview() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut app = board(dir.path(), None)?;
    app.scene.nodes[2].attrs.extra_mut().drag_ghost = false;
    let mut input = grab(&mut app, None)?;
    input.pointer_move(&mut app, Position::new(50., 76.), 1., None)?;
    assert!(app.painter.drag_ghost.is_none());
    for _ in 0..10 {
        input.tick(&mut app, None, input.deadline().unwrap())?;
    }
    assert_eq!(app.painter.access_scroll(1).unwrap().0.y, 3.);
    input.pointer_move(&mut app, BOTTOM, 1., None)?;
    input.tick(
        &mut app,
        None,
        input.deadline().unwrap() + Duration::from_secs(2),
    )?;
    assert_eq!(app.painter.access_scroll(1).unwrap().0.y, 28.);
    Ok(())
}

#[test]
fn leaving_edges_and_ending_capture_stop_the_timer_immediately() -> Result<()> {
    let dir = tempfile::tempdir()?;
    for event in [
        "drop", "escape", "blur", "unmount", "disable", "modal", "mouse", "touch", "center",
    ] {
        let mut app = board(dir.path(), None)?;
        let finger = FingerId::from_raw(1);
        let mut input = grab(&mut app, (event == "touch").then_some(finger))?;
        let at = input.deadline().unwrap();
        assert!(app.painter.drag_ghost.is_some());
        match event {
            "drop" => input.end_drag(&mut app, false)?,
            "escape" => input.press(&mut app, "Escape")?,
            "blur" => {
                input.set_window_focus(&mut app, false, 1.)?;
            }
            "mouse" => {
                input.pointer_left(&mut app, None, PointerKind::Mouse, 1.)?;
            }
            "touch" => {
                input.pointer_left(&mut app, None, PointerKind::Touch(finger), 1.)?;
                assert!(input.pointer.pressed.is_empty());
            }
            "center" => {
                input.pointer_move(&mut app, Position::new(50., 50.), 1., None)?;
            }
            _ => {
                match event {
                    "unmount" => app.scene.nodes.truncate(2),
                    "disable" => app.scene.nodes[2].attrs.disabled = true,
                    "modal" => app.scene.nodes[5].attrs.modal = true,
                    _ => unreachable!(),
                }
                app.scene.reindex();
                input.reconcile_pointer(&mut app, 1.)?;
            }
        }
        assert_eq!(
            app.painter.drag_ghost.is_some(),
            event == "center",
            "{event}"
        );
        assert!(input.deadline().is_none(), "{event}");
        assert!(!input.tick(&mut app, None, at)?);
        assert_eq!(app.painter.access_scroll(1).unwrap().0, Vec2::ZERO);
    }
    Ok(())
}
