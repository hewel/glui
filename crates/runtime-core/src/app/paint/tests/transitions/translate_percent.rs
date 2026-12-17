use super::*;
use glui_bytecode::{ClipRef, KeyValueSpec as V, KeyframeClip, KeyframeStep, PlaybackSpec};

const LINEAR: TimingSpec = TimingSpec::Tween(100, EasingSpec::Linear);

fn panel(mut style: Style, rtl: bool) -> Scene {
    let base = StyleRule::default();
    style.property(base, "width", [100, 1, 0, 0]).unwrap();
    style.property(base, "height", [40, 0, 0, 0]).unwrap();
    let mut scene = button(&[]);
    scene.nodes[1].style = style.into();
    if rtl {
        scene.nodes[1].attrs.extra_mut().direction = "rtl".into();
    }
    scene
}

#[test]
fn inline_transition_uses_live_physical_width_without_relayout() {
    let base = StyleRule::default();
    let mut style = Style::default();
    style
        .property(base, "translate_inline_percent", [-100, 0, 0, 0])
        .unwrap();
    style
        .property(
            base.and("hover", 0).unwrap(),
            "translate_inline_percent",
            [-50, 0, 0, 0],
        )
        .unwrap();
    style.push(base, StyleValue::Transition(Translate, LINEAR));
    for (rtl, sign) in [(false, -1.), (true, 1.)] {
        let scene = panel(style.clone(), rtl);
        let mut p = Painter::default();
        p.prepare(&scene, SIZE, 2.);
        let runs = p.layout_runs;
        let x = |p: &Painter| p.rect(2).unwrap().x0;
        assert_eq!(x(&p), sign * 400.);
        p.set_hover(Some(2));
        p.prepare(&scene, SIZE, 2.);
        p.advance(at(50));
        p.prepare(&scene, SIZE, 2.);
        assert_eq!(
            p.animations.local_motion(2),
            list::MotionHint::PureTranslate
        );
        assert_eq!(p.layout_runs, runs);
        assert_eq!(x(&p), sign * 300.);
        p.prepare(&scene, (600, 180), 2.);
        assert_eq!(x(&p), sign * 450.);
        p.advance(at(100));
        p.prepare(&scene, (600, 180), 2.);
        assert_eq!(x(&p), sign * 300.);
        assert!(!p.animations.is_animating());
        p.prepare(&scene, SIZE, 2.);
        assert_eq!(x(&p), sign * 200.);
    }
}

#[test]
fn exit_interrupts_enter_at_current_percentage_and_tracks_resize() {
    let mut style = Style::default();
    style.push(
        Default::default(),
        StyleValue::EnterFrom(V::TranslatePercent(100, 0), LINEAR),
    );
    style.push(
        Default::default(),
        StyleValue::ExitTo(V::TranslatePercent(-100, 0), LINEAR),
    );
    let mut scene = panel(style, false);
    let mut p = Painter::default();
    p.prepare(&scene, SIZE, 1.);
    assert_eq!(p.rect(2).unwrap().x0, 400.);
    p.advance(at(50));
    p.prepare(&scene, (600, 180), 1.);
    assert_eq!(p.rect(2).unwrap().x0, 300.);
    scene.nodes[1]
        .attrs
        .set_lifecycle(crate::app::events::NodeLifecycle {
            generation: 1,
            leaving: true,
            force_reduced: false,
            on_complete: None,
        });
    p.invalidate(2);
    p.prepare(&scene, (600, 180), 1.);
    assert_eq!(p.rect(2).unwrap().x0, 300.);
    p.advance(at(100));
    p.prepare(&scene, SIZE, 1.);
    assert_eq!(p.rect(2).unwrap().x0, -100.);
    p.advance(at(150));
    p.prepare(&scene, SIZE, 1.);
    assert_eq!(p.rect(2).unwrap().x0, -400.);
}

#[test]
fn clip_interpolates_pixels_and_percentages_as_one_translation() {
    let clip = KeyframeClip {
        initial: vec![V::Translate(10, 20)],
        steps: vec![
            KeyframeStep {
                timing: LINEAR,
                values: vec![V::TranslatePercent(50, -100)],
            },
            KeyframeStep {
                timing: LINEAR,
                values: vec![V::TranslateInlinePercent(100)],
            },
        ],
    };
    let mut style = Style::default();
    style.push(
        Default::default(),
        StyleValue::Animation(ClipRef::Shared(Arc::new(clip)), PlaybackSpec::Once(1)),
    );
    let scene = panel(style, true);
    let mut p = Painter::default();
    p.prepare(&scene, SIZE, 2.);
    let origin = p.rect(2).unwrap().origin() - Vec2::new(20., 40.);
    for (ms, dx, dy) in [(50, 110., -20.), (150, -100., -40.)] {
        p.advance(at(ms));
        p.prepare(&scene, SIZE, 2.);
        assert_eq!(p.rect(2).unwrap().origin() - origin, Vec2::new(dx, dy));
    }
}

#[test]
fn static_translate_percent_preserves_both_axes_against_physical_box() {
    let base = StyleRule::default();
    let mut style = Style::default();
    style
        .property(base, "translate_percent", [50, -25, 0, 0])
        .unwrap();
    let mut rest = Painter::default();
    rest.prepare(&panel(Style::default(), false), SIZE, 2.);
    let origin = rest.rect(2).unwrap().origin();

    let mut p = Painter::default();
    p.prepare(&panel(style, false), SIZE, 2.);
    // Box is 200x40 logical -> 400x80 physical at scale 2.0, so (50%, -25%) is (+200, -20).
    assert_eq!(p.rect(2).unwrap().origin() - origin, Vec2::new(200., -20.));
}
