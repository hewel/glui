use super::*;
use glui_bytecode::{
    RevealAxisSpec::*,
    StyleValue::{Collapse, Reveal},
};

const LINEAR: TimingSpec = TimingSpec::Tween(100, EasingSpec::Linear);
const VIEW: (u32, u32) = (160, 160);

fn panel(value: StyleValue) -> crate::app::Style {
    let mut style = Style::default();
    for (name, n) in [("start", 0), ("width", 120), ("background", 0x229944)] {
        style
            .property(Default::default(), name, [n, 0, 0, 0])
            .unwrap();
    }
    style.push(Default::default(), value);
    style.into()
}

fn example(value: StyleValue) -> Scene {
    let mut scene = Scene {
        nodes: vec![
            node(1, Kind::Column, None, &[("start", 0)]),
            node(2, Kind::Column, Some(0), &[]),
            node(3, Kind::Button, Some(1), &[("width", 100), ("height", 80)]),
            node(4, Kind::Column, Some(0), &[("height", 20), ("width", 120)]),
        ],
        ..Default::default()
    };
    scene.nodes[1].style = panel(value);
    scene.nodes[2].text = "Details".into();
    scene.reindex();
    scene
}

fn set(p: &mut Painter, scene: &mut Scene, value: StyleValue) {
    scene.nodes[1].style = panel(value);
    p.invalidate(2);
    p.prepare(scene, VIEW, 1.);
}

fn frame(p: &mut Painter, scene: &Scene, ms: u64) {
    p.advance(at(ms));
    p.prepare(scene, VIEW, 1.);
}

#[test]
fn reveal_clips_background_and_hits_without_layout() {
    for (axis, rtl) in [(Vertical, false), (Horizontal, false), (Horizontal, true)] {
        let reveal = |open| Reveal(open, axis, LINEAR);
        let mut scene = example(reveal(false));
        if rtl {
            scene.nodes[1].attrs.extra_mut().direction = "rtl".into();
        }
        let mut p = Painter::default();
        let profile = FrameProfile::enabled();
        p.set_profile(profile.clone());
        let closed = pixels(&mut p, &scene);
        assert!(!p.animations.is_animating());
        assert!(p.visible_rect(2).is_none());
        let sibling = p.rect(4);
        let full = p.rect(2).unwrap();
        assert_eq!(full.height(), 80.);
        profile.take();
        set(&mut p, &mut scene, reveal(true));
        assert!(p.visible_rect(3).is_none());
        assert!(p.animations.has_finite_motion());
        frame(&mut p, &scene, 50);
        let mid = p.visible_rect(2).unwrap();
        let (inside, outside) = match axis {
            Vertical => ((80., 20.), (80., 60.)),
            Horizontal if rtl => ((110., 40.), (50., 40.)),
            Horizontal => ((50., 40.), (110., 40.)),
        };
        assert_eq!(mid.width() * mid.height(), 4800.);
        assert_eq!(p.hit(inside.0, inside.1), Some(3));
        assert_ne!(p.hit(outside.0, outside.1), Some(3));
        assert_eq!(p.rect(4), sibling);
        let partial = pixels(&mut p, &scene);
        frame(&mut p, &scene, 100);
        assert_eq!(p.visible_rect(2), Some(full));
        assert_eq!(p.rect(4), sibling);
        let opened = pixels(&mut p, &scene);
        assert!(opened != closed);
        for (i, px) in partial.chunks_exact(4).enumerate() {
            let source = if mid.contains(Point::new((i % 160) as f64, (i / 160) as f64)) {
                &opened
            } else {
                &closed
            };
            assert_eq!(px, &source[4 * i..4 * i + 4]);
        }
        let c = profile.take();
        assert_eq!(
            (c.taffy_solves, c.styles_written, c.text_measured),
            (0, 0, 0)
        );
        assert!(!p.animations.has_presentation());
        set(&mut p, &mut scene, reveal(false));
        frame(&mut p, &scene, 150);
        assert_eq!(p.visible_rect(2), Some(mid));
        set(&mut p, &mut scene, reveal(true));
        assert_eq!(p.visible_rect(2), Some(mid));
        p.set_reduced_motion(true);
        p.prepare(&scene, VIEW, 1.);
        assert_eq!(p.visible_rect(2), Some(full));
        set(&mut p, &mut scene, reveal(false));
        assert!(p.visible_rect(3).is_none());
        assert!(!p.animations.has_finite_motion());
    }
}

#[test]
fn collapse_measures_before_projection_retargets_and_releases_auto_height() {
    let collapse = |open| Collapse(open, LINEAR);
    let mut scene = example(collapse(false));
    let mut p = Painter::default();
    let profile = FrameProfile::enabled();
    p.set_profile(profile.clone());
    p.prepare(&scene, VIEW, 1.);
    let y = |p: &Painter| p.rect(4).unwrap().y0;
    assert_eq!(y(&p), 0.);
    assert!(!p.animations.is_animating());
    set(&mut p, &mut scene, collapse(true));
    assert_eq!(y(&p), 0.);
    assert!(p.visible_rect(3).is_none());
    assert_ne!(p.hit(80., 10.), Some(3));
    assert!(p.animations.has_finite_motion());
    profile.take();
    frame(&mut p, &scene, 50);
    assert_eq!(profile.take().taffy_solves, 1);
    assert_eq!(y(&p), 40.);
    assert_ne!(p.hit(80., 60.), Some(3));
    set(&mut p, &mut scene, collapse(false));
    assert_eq!(y(&p), 40.);
    frame(&mut p, &scene, 100);
    assert_eq!(y(&p), 20.);
    set(&mut p, &mut scene, collapse(true));
    assert_eq!(y(&p), 20.);
    frame(&mut p, &scene, 150);
    assert_eq!(y(&p), 50.);
    frame(&mut p, &scene, 200);
    assert_eq!(y(&p), 80.);
    assert!(!p.animations.has_finite_motion());
    scene
        .nodes
        .insert(3, node(5, Kind::Column, Some(1), &[("height", 40)]));
    scene.reindex();
    p.structure_changed(&scene);
    p.prepare(&scene, VIEW, 1.);
    assert_eq!(y(&p), 120.);
    set(&mut p, &mut scene, collapse(false));
    assert_eq!(y(&p), 120.);
    frame(&mut p, &scene, 250);
    assert_eq!(y(&p), 60.);
    frame(&mut p, &scene, 300);
    assert_eq!(y(&p), 0.);
    set(&mut p, &mut scene, collapse(true));
    p.set_reduced_motion(true);
    p.prepare(&scene, VIEW, 1.);
    assert_eq!(y(&p), 120.);
    set(&mut p, &mut scene, collapse(false));
    assert_eq!(y(&p), 0.);
    assert!(!p.animations.is_animating());
}

#[test]
fn spring_reversals_carry_velocity_and_zero_or_scoped_reduction_snap() {
    for collapse in [false, true] {
        let value = |open, ms| {
            if collapse {
                Collapse(open, TimingSpec::Spring(ms))
            } else {
                Reveal(open, Vertical, TimingSpec::Spring(ms))
            }
        };
        let mut scene = example(value(true, 200));
        let mut p = Painter::default();
        p.prepare(&scene, VIEW, 1.);
        assert!(!p.animations.is_animating());
        let height = |p: &Painter| p.visible_rect(2).map_or(0., |r| r.height());
        assert_eq!(height(&p), 80.);
        set(&mut p, &mut scene, value(false, 200));
        frame(&mut p, &scene, 25);
        let mid = height(&p);
        set(&mut p, &mut scene, value(true, 200));
        assert_eq!(height(&p), mid);
        frame(&mut p, &scene, 30);
        assert!(height(&p) < mid);
        set(&mut p, &mut scene, value(false, 0));
        assert_eq!(height(&p), 0.);
        assert!(!p.animations.is_animating());
        scene.nodes[1]
            .attrs
            .set_lifecycle(crate::app::events::NodeLifecycle {
                generation: 1,
                leaving: false,
                force_reduced: true,
                on_complete: None,
            });
        set(&mut p, &mut scene, value(true, 200));
        assert_eq!(height(&p), 80.);
        assert!(!p.animations.has_finite_motion());
    }
}
