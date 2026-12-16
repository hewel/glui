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

fn constraints(node: &mut Node, width: &str, available: bool) {
    let mut budget = Budget::new(1, crate::app::budget::retained_bytes(node)).unwrap();
    node.attrs.set("anchor_width", width, &mut budget).unwrap();
    node.attrs
        .set(
            "anchor_max_available_height",
            if available { "true" } else { "false" },
            &mut budget,
        )
        .unwrap();
}

#[test]
fn matched_overlay_uses_trigger_width_at_fractional_scale() {
    let mut scene = scene(10, 10, "bottom,start,4,8,true,true,id:trigger");
    constraints(&mut scene.nodes[2], "match", false);
    let mut painter = Painter::default();
    painter.prepare(&scene, (250, 250), 1.25);
    assert_eq!(painter.rect(2).unwrap().width(), 50.);
    assert_eq!(
        painter.rect(1).unwrap().width(),
        painter.rect(2).unwrap().width()
    );
    painter.prepare(&scene, (55, 250), 1.25);
    assert_eq!(painter.visible_rect(2).unwrap().width(), 35.);
}

#[test]
fn at_least_width_preserves_wider_intrinsic_content() {
    let mut scene = scene(10, 10, "bottom,start,4,8,true,true,id:trigger");
    scene.nodes[2] = node(2, Kind::Column, Some(0), &[]);
    attach(&mut scene.nodes[2], "bottom,start,4,8,true,true,id:trigger");
    constraints(&mut scene.nodes[2], "at_least", false);
    scene.nodes.push(node(
        3,
        Kind::Column,
        Some(2),
        &[("width", 92), ("height", 20)],
    ));
    scene.reindex();
    let mut painter = Painter::default();
    painter.prepare(&scene, (240, 200), 1.);
    assert_eq!(painter.rect(2).unwrap().width(), 92.);
    painter.prepare(&scene, (86, 200), 1.);
    assert_eq!(painter.rect(2).unwrap().width(), 70.);
    scene.nodes[3] = node(3, Kind::Column, Some(2), &[("width", 18), ("height", 20)]);
    painter.invalidate(3);
    painter.prepare(&scene, (240, 200), 1.);
    assert_eq!(painter.rect(2).unwrap().width(), 40.);
}

#[test]
fn available_height_uses_flipped_side() {
    // Center the trigger so neither horizontal side exposes more area than Top.
    let mut scene = scene(70, 130, "bottom,start,6,8,true,true,id:trigger");
    scene.nodes[2].style = node(2, Kind::Button, Some(0), &[("width", 100), ("height", 240)]).style;
    constraints(&mut scene.nodes[2], "intrinsic", true);
    let mut painter = Painter::default();
    painter.prepare(&scene, (180, 180), 1.);
    assert_eq!(
        painter.visible_rect(2),
        Some(Rect::new(70., 8., 170., 124.))
    );
    let runs = painter.layout_runs;
    painter.mark_changed(2, false);
    painter.prepare(&scene, (180, 180), 1.);
    assert_eq!(painter.layout_runs, runs);

    for side in ["left", "right"] {
        attach(
            &mut scene.nodes[2],
            &format!("{side},start,6,8,false,true,id:trigger"),
        );
        painter.invalidate(2);
        painter.prepare(&scene, (260, 180), 1.);
        assert_eq!(painter.rect(2).unwrap().height(), 164.);
    }
    attach(
        &mut scene.nodes[2],
        "bottom,start,20,8,false,true,id:trigger",
    );
    painter.invalidate(2);
    painter.prepare(&scene, (180, 180), 1.);
    assert_eq!(painter.nodes[&2].rect.height(), 0.);
}

#[test]
fn narrowing_reflows_content_within_height_cap() {
    let mut scene = scene(20, 10, "bottom,start,4,8,false,true,id:trigger");
    scene.nodes[2].kind = Kind::Row;
    scene.nodes[2].style = node(
        2,
        Kind::Row,
        Some(0),
        &[
            ("width", 160),
            ("wrap", 1),
            ("overflow", 2),
            ("max_height", 68),
        ],
    )
    .style;
    for id in 3..7 {
        scene.nodes.push(node(
            id,
            Kind::Column,
            Some(2),
            &[("width", 36), ("height", 24), ("shrink", 0)],
        ));
    }
    scene.reindex();
    let mut painter = Painter::default();
    painter.prepare(&scene, (240, 200), 1.);
    assert_eq!(painter.rect(2).unwrap().height(), 24.);
    constraints(&mut scene.nodes[2], "match", true);
    painter.mark_changed(2, false);
    painter.prepare(&scene, (240, 200), 1.);
    assert_eq!(painter.rect(2).unwrap().size(), kurbo::Size::new(40., 68.));
    assert!(painter.rect(4).unwrap().y0 > painter.rect(3).unwrap().y0);
    painter.prepare(&scene, (240, 108), 1.);
    assert_eq!(painter.rect(2).unwrap().height(), 56.);
    assert!(painter.scroll_range(2).unwrap().2.y > 0.);
}

#[test]
fn scroll_and_resize_recompute_overlay_constraints() {
    let mut scene = scene(20, 80, "bottom,start,4,8,false,true,id:trigger");
    scene.nodes[2].style = node(2, Kind::Button, Some(0), &[("width", 60), ("height", 220)]).style;
    constraints(&mut scene.nodes[2], "match", true);
    scene.nodes.push(node(
        3,
        Kind::Column,
        Some(0),
        &[("width", 100), ("height", 500), ("shrink", 0)],
    ));
    scene.reindex();
    let mut painter = Painter::default();
    painter.prepare(&scene, (240, 180), 1.);
    assert_eq!(painter.rect(2).unwrap().height(), 58.);
    assert!(painter.scroll_to(0, 0, 40));
    assert_eq!(
        painter.visible_rect(2),
        Some(Rect::new(20., 74., 60., 172.))
    );
    painter.prepare(&scene, (240, 180), 1.);
    assert_eq!(painter.nodes[&2].solver.final_layout.size.height, 98.);
    assert!(painter.access_scroll_by(0, Vec2::new(0., -20.)));
    painter.prepare(&scene, (240, 180), 1.);
    assert_eq!(painter.rect(2).unwrap().height(), 78.);
    painter.prepare(&scene, (240, 220), 1.);
    assert_eq!(painter.rect(2).unwrap().height(), 118.);
    scene.nodes[1].style = node(
        1,
        Kind::Column,
        Some(0),
        &[("position", 1), ("top", 40), ("width", 64), ("height", 30)],
    )
    .style;
    painter.invalidate(1);
    painter.prepare(&scene, (240, 220), 1.);
    assert_eq!(painter.rect(2).unwrap().size(), kurbo::Size::new(64., 158.));
}

#[test]
fn removing_constraints_restores_natural_size() {
    let mut scene = scene(15, 20, "bottom,start,4,8,false,true,id:trigger");
    scene.nodes[2].style = node(2, Kind::Button, Some(0), &[("width", 110), ("height", 100)]).style;
    constraints(&mut scene.nodes[2], "match", true);
    let mut painter = Painter::default();
    painter.prepare(&scene, (180, 140), 1.);
    assert_eq!(painter.rect(2).unwrap().size(), kurbo::Size::new(40., 78.));
    constraints(&mut scene.nodes[2], "intrinsic", false);
    painter.mark_changed(2, false);
    painter.prepare(&scene, (180, 140), 1.);
    assert_eq!(
        painter.rect(2).unwrap().size(),
        kurbo::Size::new(110., 100.)
    );
    constraints(&mut scene.nodes[2], "match", true);
    scene.nodes[2].attrs.extra_mut().anchor_backdrop = true;
    painter.mark_changed(2, false);
    painter.prepare(&scene, (180, 140), 1.);
    assert_eq!(painter.visible_rect(2), Some(painter.bounds));
}

#[test]
fn nested_anchors_follow_constrained_parent() {
    let mut scene = scene(10, 20, "bottom,start,4,8,false,true,id:trigger");
    scene.nodes[2].style = node(2, Kind::Column, Some(0), &[("width", 100), ("height", 180)]).style;
    constraints(&mut scene.nodes[2], "match", true);
    let mut child = node(3, Kind::Button, Some(2), &[("width", 12), ("height", 20)]);
    attach(&mut child, "right,end,2,8,false,true,parent");
    constraints(&mut child, "match", true);
    scene.nodes.push(child);
    scene.reindex();
    let mut painter = Painter::default();
    painter.prepare(&scene, (200, 160), 1.);
    assert_eq!(
        painter.visible_rect(2),
        Some(Rect::new(10., 54., 50., 152.))
    );
    assert_eq!(
        painter.visible_rect(3),
        Some(Rect::new(52., 132., 92., 152.))
    );
    assert_eq!(painter.hit(90., 150.), Some(3));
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
    assert!(attrs.set("anchor_width", "wide", &mut budget).is_err());
    assert!(
        attrs
            .set("anchor_max_available_height", "1", &mut budget)
            .is_err()
    );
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
fn anchored_enter_keeps_solved_edge_for_popup_and_inset_card() {
    use glui_bytecode::{EasingSpec, KeyValueSpec, OriginSpec, Style, StyleValue, TimingSpec};
    for inner in [false, true] {
        let mut s = scene(60, 120, "bottom,start,4,8,true,true,id:trigger");
        s.nodes[2].kind = Kind::Column;
        let mut raw = Style::default();
        let rule = StyleRule::default();
        for (key, n) in [("width", 80), ("height", 40), ("padding", 4)] {
            raw.property(rule, key, [n, 0, 0, 0]).unwrap();
        }
        let id = if inner {
            s.nodes[2].style = raw.into();
            s.nodes.push(node(3, Kind::Column, Some(2), &[]));
            raw = Style::default();
            raw.property(rule, "width", [72, 0, 0, 0]).unwrap();
            raw.property(rule, "height", [32, 0, 0, 0]).unwrap();
            3
        } else {
            2
        };
        raw.push(rule, StyleValue::TransformOrigin(OriginSpec::Anchor));
        for v in [KeyValueSpec::Scale(50), KeyValueSpec::Translate(0, -8)] {
            raw.push(
                rule,
                StyleValue::EnterFrom(v, TimingSpec::Tween(100, EasingSpec::Linear)),
            );
        }
        s.nodes[id as usize].style = raw.into();
        s.reindex();
        let mut p = Painter::default();
        let inset = if inner { 4. } else { 0. };
        p.prepare(&s, (200, 220), 1.);
        let bottom = p.rect(id).unwrap();
        assert_eq!(bottom.y0, 154. - 8. + inset * 0.5);
        assert_eq!(bottom.x0, 70. + inset * 0.5);
        p.prepare(&s, (200, 200), 1.);
        assert_eq!(p.rect(id).unwrap().y1, 116. - 8. - inset * 0.5);
        for ms in [25, 50, 75, 100] {
            p.advance(FrameTime {
                elapsed: crate::Duration::from_millis(ms),
                frame_id: ms,
            });
            p.prepare(&s, (200, 200), 1.);
            let t = ms as f64 / 100.;
            let rect = p.rect(id).unwrap();
            assert_eq!(rect.y1, 116. - 8. * (1. - t) - inset * (0.5 + t * 0.5));
            assert_eq!(rect.width(), (80. - 2. * inset) * (0.5 + t * 0.5));
        }
    }
}

#[test]
fn percent_and_pixel_pivots_use_local_scaled_coordinates() {
    use glui_bytecode::{OriginSpec, Style, StyleValue};
    for (origin, x, y) in [
        (OriginSpec::Percent(0, 0), 0., 0.),
        (OriginSpec::Px(5, 7), 5., 7.),
    ] {
        let mut s = scene(10, 10, "bottom,start,0,0,true,true,id:trigger");
        let mut raw = Style::default();
        for (name, n) in [("width", 40), ("height", 30), ("scale", 50)] {
            raw.property(Default::default(), name, [n, 0, 0, 0])
                .unwrap();
        }
        raw.push(Default::default(), StyleValue::TransformOrigin(origin));
        s.nodes[1].style = raw.into();
        let mut p = Painter::default();
        p.prepare(&s, (400, 400), 2.);
        let item = &p.nodes[&1];
        assert_eq!(
            item.visual_rect.origin().to_vec2() - item.location,
            Vec2::new(x, y)
        );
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
