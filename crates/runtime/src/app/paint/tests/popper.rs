use super::*;
use crate::app::{budget::Budget, events::Attributes};
use AnchorFailure::*;

fn attach(node: &mut Node, spec: &str) {
    let mut budget = Budget::new(1, crate::app::budget::retained_bytes(node)).unwrap();
    node.attrs.set("anchor", spec, &mut budget).unwrap();
}

fn scene(x: i64, y: i64, spec: &str) -> Scene {
    let mut trigger = node(
        1,
        Kind::Column,
        Some(0),
        &[
            ("position", 1),
            ("left", x),
            ("top", y),
            ("width", 40),
            ("height", 30),
        ],
    );
    trigger.attrs.id = "trigger".into();
    let mut popup = node(2, Kind::Button, Some(0), &[("width", 20), ("height", 10)]);
    attach(&mut popup, spec);
    let mut scene = Scene {
        nodes: vec![node(0, Kind::Column, None, &[]), trigger, popup],
        ..Default::default()
    };
    scene.reindex();
    scene
}

#[test]
fn anchored_repaint_keeps_constraints_until_placement_changes() {
    let mut scene = scene(40, 20, "bottom,start,4,8,true,true,id:trigger");
    let mut painter = Painter::default();
    let before = pixels(&mut painter, &scene);
    let runs = painter.layout_runs;
    let rect = painter.rect(2);
    scene.nodes[2].style = node(
        2,
        Kind::Button,
        Some(0),
        &[("width", 20), ("height", 10), ("background", 0xff0000)],
    )
    .style;
    painter.mark_changed(2, false);
    let after = pixels(&mut painter, &scene);
    assert!(before != after);
    assert_eq!(painter.layout_runs, runs);
    assert_eq!(painter.rect(2), rect);
    attach(&mut scene.nodes[2], "right,start,4,8,true,true,id:trigger");
    painter.mark_changed(2, false);
    painter.prepare(&scene, (160, 160), 1.);
    assert_eq!(painter.layout_runs, runs + 1);
    assert_ne!(painter.rect(2), rect);
    scene.nodes[2].attrs.extra_mut().anchor_backdrop = true;
    painter.mark_changed(2, false);
    painter.prepare(&scene, (160, 160), 1.);
    assert_eq!(painter.layout_runs, runs + 2);
    assert_eq!(painter.nodes[&2].rect, painter.bounds);
}

#[test]
fn validation_and_replacement_budget() {
    let mut attrs = Attributes::default();
    let mut budget = Budget::new(0, 0).unwrap();
    for value in [
        "x,start,8,8,true,true,parent",
        "top,middle,0,8,true,true,parent",
        "top,end,-1,8,true,true,parent",
        "top,end,8,16385,true,true,parent",
        "left,end,8,8,1,true,parent",
        "left,end,8,8,true,false,id:",
        "left,end,8,8,true,false,parent,x",
        "right,start",
        &format!("right,start,8,8,true,true,id:{}", "x".repeat(257)),
    ] {
        assert!(attrs.set("anchor", value, &mut budget).is_err(), "{value}");
    }
    attrs
        .set("anchor", "top,start,0,16384,true,true,id:a,b", &mut budget)
        .unwrap();
    assert_eq!(budget.bytes(), 3);
    attrs
        .set("anchor", "bottom,end,8,8,false,false,parent", &mut budget)
        .unwrap();
    assert_eq!(budget.bytes(), 0);
}

#[test]
fn first_frame_edges_alignment_and_rtl() {
    for (side, positions) in [
        ("top", [(100, 82), (110, 82), (120, 82)]),
        ("bottom", [(100, 138), (110, 138), (120, 138)]),
        ("left", [(72, 100), (72, 110), (72, 120)]),
        ("right", [(148, 100), (148, 110), (148, 120)]),
    ] {
        for (i, align) in ["start", "center", "end"].into_iter().enumerate() {
            for rtl in [false, true] {
                let mut scene = scene(
                    100,
                    100,
                    &format!("{side},{align},8,8,true,true,id:trigger"),
                );
                scene.nodes[2].attrs.extra_mut().direction = if rtl { "rtl" } else { "ltr" }.into();
                scene.nodes[0].attrs.extra_mut().direction = "ltr".into();
                let mut painter = Painter::default();
                painter.prepare(&scene, (300, 300), 1.);
                let (x, y) = positions[if rtl && matches!(side, "top" | "bottom") {
                    2 - i
                } else {
                    i
                }];
                let (x, y) = (f64::from(x), f64::from(y));
                assert_eq!(
                    painter.visible_rect(2),
                    Some(Rect::new(x, y, x + 20., y + 10.)),
                    "{side} {align} {rtl}"
                );
                assert_eq!(painter.hit(x + 1., y + 1.), Some(2));
                assert_eq!(painter.local_position(2, x + 1., y + 1.), Some((1., 1.)));
            }
        }
    }
}

#[test]
fn flips_shift_and_scaled_snapping() {
    for (side, x, y, size, expected) in [
        ("bottom", 80, 165, (200, 200), (80., 147.)),
        ("top", 80, 2, (200, 200), (80., 40.)),
        ("right", 155, 80, (200, 200), (127., 80.)),
        ("left", 0, 80, (200, 200), (48., 80.)),
        ("top", 80, 15, (200, 60), (128., 15.)),
        ("bottom", 155, 15, (200, 60), (127., 15.)),
        ("bottom", 0, 80, (200, 200), (8., 118.)),
        ("bottom", 179, 80, (200, 200), (172., 118.)),
        ("left", 80, 195, (200, 200), (52., 182.)),
        // None fit. The top exposes six pixels, more than any other side.
        ("bottom", 20, 22, (80, 70), (20., 4.)),
    ] {
        let scene = scene(x, y, &format!("{side},start,8,8,true,true,id:trigger"));
        let mut painter = Painter::default();
        painter.prepare(&scene, size, 1.);
        assert_eq!(
            painter.rect(2).unwrap().origin(),
            Point::from(expected),
            "{side} {x} {y}"
        );
    }
    let mut painter = Painter::default();
    let mut scene = scene(1, 40, "bottom,start,7,9,true,true,id:trigger");
    painter.prepare(&scene, (400, 400), 2.);
    assert_eq!(
        painter.visible_rect(2),
        Some(Rect::new(18., 154., 58., 174.))
    );
    attach(&mut scene.nodes[2], "top,start,7,9,false,false,id:trigger");
    painter.invalidate(2);
    painter.prepare(&scene, (400, 400), 2.);
    assert_eq!(painter.rect(2).unwrap().origin(), Point::new(2., 46.));
    scene.nodes[1].style = node(
        1,
        Kind::Column,
        Some(0),
        &[
            ("position", 1),
            ("left", 1),
            ("top", 12),
            ("width", 40),
            ("height", 30),
        ],
    )
    .style;
    painter.invalidate(1);
    painter.prepare(&scene, (400, 400), 2.);
    assert_eq!(painter.rect(2).unwrap().y0, -10.);
}

#[test]
fn bounded_reflow_and_growth() {
    let mut scene = scene(80, 80, "bottom,start,8,10,true,true,id:trigger");
    scene.nodes[2].style = node(
        2,
        Kind::Column,
        Some(0),
        &[("width", 400), ("height", 300), ("overflow", 2)],
    )
    .style;
    let mut painter = Painter::default();
    painter.prepare(&scene, (200, 160), 1.);
    assert_eq!(painter.layout_runs, 2);
    assert_eq!(
        painter.rect(2).unwrap().size(),
        kurbo::Size::new(180., 140.)
    );
    painter.prepare(&scene, (800, 600), 1.);
    assert_eq!(painter.layout_runs, 3);
    assert_eq!(
        painter.visible_rect(2).unwrap().size(),
        kurbo::Size::new(400., 300.)
    );
    painter.prepare(&scene, (10, 10), 1.);
    assert_eq!(painter.layout_runs, 5);
    assert!(painter.visible_rect(2).is_none());
}

#[test]
fn errors_are_recoverable_and_scoped() {
    let mut scene = scene(80, 80, "bottom,start,8,8,true,true,id:trigger");
    let mut painter = Painter::default();
    let mut check = |scene: &mut Scene, expected: &[(NodeId, AnchorFailure)]| {
        scene.reindex();
        painter.structure_changed(scene);
        for node in &scene.nodes {
            painter.invalidate(node.id);
        }
        painter.prepare(scene, (300, 300), 1.);
        assert_eq!(
            painter.anchor_diagnostics(),
            expected
                .iter()
                .map(|&(node, failure)| AnchorDiagnostic { node, failure })
                .collect::<Vec<_>>()
        );
        for &(id, _) in expected {
            assert!(painter.is_overlay_hidden(id));
            assert!(!painter.visible_ids().contains(&id));
        }
        if expected.is_empty() {
            assert!(painter.visible_rect(2).is_some());
        }
    };
    check(&mut scene, &[]);
    let trigger = scene.nodes.remove(1);
    check(&mut scene, &[(2, Missing)]);
    scene.nodes.insert(1, trigger);
    scene.nodes[0].attrs.id = "trigger".into();
    check(&mut scene, &[(2, Duplicate)]);
    scene.nodes[2].attrs.modal = true;
    check(&mut scene, &[(2, Blocked)]);
    scene.nodes[2].attrs.modal = false;
    scene.nodes[0].attrs.id.clear();
    scene.nodes[1].attrs.disabled = true;
    check(&mut scene, &[(2, Blocked)]);
    scene.nodes[1].attrs.disabled = false;
    scene.nodes[2].attrs.id = "popup".into();
    attach(&mut scene.nodes[1], "top,start,8,8,true,true,id:popup");
    check(&mut scene, &[(1, Cycle), (2, Cycle)]);
    scene.nodes[1].attrs.extra_mut().anchor = None;
    attach(&mut scene.nodes[2], "top,start,8,8,true,true,id:popup");
    check(&mut scene, &[(2, Cycle)]);
    scene.nodes.push(node(3, Kind::Button, Some(2), &[]));
    scene.nodes[3].attrs.id = "child".into();
    attach(&mut scene.nodes[2], "top,start,8,8,true,true,id:child");
    check(&mut scene, &[(2, Cycle)]);
    attach(&mut scene.nodes[2], "top,start,8,8,true,true,id:trigger");
    check(&mut scene, &[]);
    attach(&mut scene.nodes[0], "top,start,8,8,true,true,parent");
    check(&mut scene, &[(0, Missing)]);
}

#[test]
fn forward_anchors_follow_positioned_targets() {
    let mut scene = scene(80, 80, "bottom,start,8,8,true,true,id:trigger");
    scene.nodes[2].attrs.id = "popup".into();
    let mut other = node(3, Kind::Button, Some(0), &[("width", 10), ("height", 10)]);
    attach(&mut other, "right,start,2,0,true,true,id:popup");
    scene.nodes.insert(1, other);
    scene.reindex();
    let mut painter = Painter::default();
    painter.prepare(&scene, (300, 300), 1.);
    assert_eq!(
        painter.visible_rect(3),
        Some(Rect::new(102., 118., 112., 128.))
    );
}
