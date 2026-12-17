use glui_bytecode::StyleRule;
use glui_vm::Value;
use kurbo::Point;

use super::*;

mod popper;

mod transitions {
    use super::*;
    use crate::app::FrameProfile;
    use glui_bytecode::{
        EasingSpec, MotionProperty, MotionProperty::*, Style, StyleValue, TimingSpec,
    };

    const SIZE: (u32, u32) = (400, 180);

    fn at(ms: u64) -> FrameTime {
        FrameTime {
            elapsed: crate::Duration::from_millis(ms),
            frame_id: ms,
        }
    }

    mod layout_motion;
    mod translate_percent;

    fn rows(keyed: bool, timing: TimingSpec) -> Scene {
        let mut list = node(1, Kind::Column, None, &[]);
        list.keyed_container = keyed;
        let mut style = Style::default();
        style.push(Default::default(), StyleValue::Flip(timing));
        style.property(Default::default(), "start", [0; 4]).unwrap();
        style
            .property(Default::default(), "overflow", [2, 0, 0, 0])
            .unwrap();
        list.style = style.into();
        let mut scene = Scene {
            nodes: vec![list],
            ..Default::default()
        };
        for id in 2..=4 {
            let mut row = node(
                id,
                Kind::Button,
                Some(0),
                &[("width", 80), ("height", 40), ("translate", 20)],
            );
            row.text = id.to_string();
            scene.nodes.push(row);
        }
        scene.reindex();
        scene
    }

    fn reverse(p: &mut Painter, scene: &mut Scene) {
        scene.nodes[1..].reverse();
        scene.reindex();
        p.structure_changed(scene);
        p.prepare(scene, SIZE, 1.);
    }

    #[test]
    fn flip_moves_hit_bounds_and_preserves_author_translation_without_layout() {
        let mut scene = rows(true, TimingSpec::Tween(100, EasingSpec::Linear));
        let mut p = Painter::default();
        let profile = FrameProfile::enabled();
        p.set_profile(profile.clone());
        p.prepare(&scene, SIZE, 1.);
        assert!(!p.animations.is_animating());
        let origin = p.rect(2).unwrap();
        reverse(&mut p, &mut scene);
        assert_eq!(p.rect(2), Some(origin));
        assert!(p.animations.has_finite_motion());
        assert_eq!(
            p.animations.local_motion(2),
            list::MotionHint::PureTranslate
        );
        profile.take();
        p.advance(at(20));
        p.prepare(&scene, SIZE, 1.);
        let mid = p.rect(2).unwrap();
        let sample = p.presented(&p.nodes[&2]);
        assert_eq!(sample.translate(), (20., 0.));
        assert_eq!(sample.flip(), (0., -64.));
        assert_eq!(mid, origin + Vec2::new(0., 16.));
        assert_eq!(p.hit(mid.center().x, mid.y0 + 4.), Some(2));
        assert_ne!(p.hit(mid.center().x, origin.y0 + 4.), Some(2));
        let c = profile.take();
        assert_eq!(
            (c.taffy_solves, c.styles_written, c.text_measured),
            (0, 0, 0)
        );
        p.advance(at(100));
        p.prepare(&scene, SIZE, 1.);
        assert_eq!(p.rect(2), Some(origin + Vec2::new(0., 80.)));
        assert!(!p.animations.has_finite_motion());
        assert!(!p.animations.has_presentation());
    }

    #[test]
    fn flip_spring_reversal_preserves_position_and_velocity() {
        let mut scene = rows(true, TimingSpec::Spring(220));
        let mut p = Painter::default();
        p.prepare(&scene, SIZE, 1.);
        reverse(&mut p, &mut scene);
        let y = |p: &Painter| p.rect(2).unwrap().y0;
        p.advance(at(39));
        p.prepare(&scene, SIZE, 1.);
        let before = y(&p);
        p.advance(at(40));
        p.prepare(&scene, SIZE, 1.);
        let turn = y(&p);
        reverse(&mut p, &mut scene);
        assert!((y(&p) - turn).abs() < 0.001);
        p.advance(at(41));
        p.prepare(&scene, SIZE, 1.);
        let incoming = turn - before;
        assert!(incoming > 0.5);
        assert!((y(&p) - turn - incoming).abs() < 0.15);
        p.advance(at(260));
        p.prepare(&scene, SIZE, 1.);
        assert!(!p.animations.is_animating());
    }

    #[test]
    fn flip_ignores_scroll_and_drops_removed_rows_without_animating_insertions() {
        let mut scene = rows(true, TimingSpec::Spring(220));
        let mut p = Painter::default();
        p.prepare(&scene, (SIZE.0, 70), 1.);
        assert!(p.access_scroll_by(1, Vec2::new(0., 12.)));
        // Force a solve without moving the centered rows horizontally.
        p.prepare(&scene, (SIZE.0, 71), 1.);
        assert!(!p.animations.is_animating());
        reverse(&mut p, &mut scene);
        assert!(p.animations.is_animating());
        scene.nodes[1].id = 5;
        scene.nodes[3].id = 6;
        scene.reindex();
        p.structure_changed(&scene);
        p.prepare(&scene, SIZE, 1.);
        assert!(!p.animations.has_finite_motion());
        assert!(!p.animations.has_presentation());
    }

    #[test]
    fn flip_requires_keyed_parent_and_respects_zero_and_reduced_motion() {
        for (keyed, ms, forced) in [
            (false, 220, false),
            (true, 0, false),
            (true, 220, true),
            (true, 220, false),
        ] {
            let mut scene = rows(keyed, TimingSpec::Spring(ms));
            if forced {
                scene.nodes[0]
                    .attrs
                    .set_lifecycle(crate::app::events::NodeLifecycle {
                        generation: 1,
                        leaving: false,
                        force_reduced: true,
                        on_complete: None,
                    });
            }
            let mut p = Painter::default();
            p.prepare(&scene, SIZE, 1.);
            let end = p.rect(4);
            reverse(&mut p, &mut scene);
            if keyed && ms > 0 && !forced {
                assert!(p.animations.is_animating());
                p.set_reduced_motion(true);
                p.prepare(&scene, SIZE, 1.);
            }
            assert!(!p.animations.is_animating());
            assert_eq!(p.rect(2), end);
        }
    }

    fn button(properties: &[(MotionProperty, &str, i64, i64)]) -> Scene {
        let base = StyleRule::default();
        let hover = base.and("hover", 0).unwrap();
        let mut raw = Style::default();
        raw.property(base, "width", [80, 0, 0, 0]).unwrap();
        raw.property(base, "height", [40, 0, 0, 0]).unwrap();
        for &(prop, name, from, to) in properties {
            raw.property(base, name, [from, 0, 0, 0]).unwrap();
            raw.property(hover, name, [to, 0, 0, 0]).unwrap();
            raw.push(
                base,
                StyleValue::Transition(prop, TimingSpec::Tween(100, EasingSpec::Linear)),
            );
        }
        let mut btn = node(2, Kind::Button, Some(0), &[]);
        btn.style = raw.into();
        let mut scene = Scene {
            nodes: vec![node(1, Kind::Column, None, &[]), btn],
            ..Default::default()
        };
        scene.reindex();
        scene
    }

    #[test]
    fn keyframes_seek_hold_release_and_replay_only_on_new_run() {
        use glui_bytecode::{
            ClipRef, KeyValueSpec as V, KeyframeClip, KeyframeStep, PlaybackSpec::*,
        };
        let timing = TimingSpec::Tween(100, EasingSpec::Linear);
        let clip = Arc::new(KeyframeClip {
            initial: vec![V::Rotate(0)],
            steps: vec![
                KeyframeStep {
                    timing: TimingSpec::Tween(400, EasingSpec::Linear),
                    values: vec![V::Rotate(360)],
                },
                KeyframeStep {
                    timing,
                    values: vec![V::Opacity(0)],
                },
                KeyframeStep {
                    timing,
                    values: vec![V::Rotate(0)],
                },
            ],
        });
        let style = |mode, opacity| {
            let mut s = Style::default();
            let rule = StyleRule::default();
            s.push(
                rule,
                StyleValue::Animation(ClipRef::Shared(clip.clone()), mode),
            );
            s.property(rule, "opacity", [opacity, 0, 0, 0]).unwrap();
            s.push(rule, StyleValue::Transition(Opacity, timing));
            s.push(rule, StyleValue::Transition(Translate, timing));
            s.property(rule, "translate", [opacity, 0, 0, 0]).unwrap();
            s.into()
        };
        let mut scene = button(&[]);
        scene.nodes[1].style = style(Once(1), 100);
        let mut p = Painter::default();
        let profile = FrameProfile::enabled();
        p.set_profile(profile.clone());
        p.prepare(&scene, SIZE, 1.);
        profile.take();
        let sample = |p: &mut Painter, scene: &Scene, time| {
            p.advance(at(time));
            p.prepare(scene, SIZE, 1.);
            let v = p.presented(&p.nodes[&2]);
            (v.rotate(), v.opacity(), v.translate().0)
        };
        assert_eq!(sample(&mut p, &scene, 100).0, 90.);
        assert!(p.animations.has_active_transform());
        assert!(p.animations.is_paint_animating(2));
        assert!(!p.animations.has_active_ink());
        let c = profile.take();
        assert_eq!(
            (
                c.taffy_solves,
                c.styles_written,
                c.text_measured,
                c.text_shaped
            ),
            (0, 0, 0, 0)
        );
        scene.nodes[1].style = style(Once(1), 50);
        p.invalidate(2);
        p.prepare(&scene, SIZE, 1.);
        assert_eq!(sample(&mut p, &scene, 150), (135., Some(1.), 75.));
        assert_eq!(sample(&mut p, &scene, 200).0, 180.);
        assert_eq!(sample(&mut p, &scene, 550), (180., Some(0.), 50.));
        assert_eq!(sample(&mut p, &scene, 600), (0., Some(0.5), 50.));
        scene.nodes[1].style = style(Once(1), 70);
        p.invalidate(2);
        p.prepare(&scene, SIZE, 1.);
        assert_eq!(sample(&mut p, &scene, 700).0, 0.);
        assert!(!p.animations.is_animating());
        scene.nodes[1].style = style(Once(2), 70);
        p.invalidate(2);
        p.prepare(&scene, SIZE, 1.);
        assert_eq!(sample(&mut p, &scene, 800).0, 90.);
        scene.nodes[1].style = style(DecorativeLoop, 70);
        p.invalidate(2);
        p.prepare(&scene, SIZE, 1.);
        profile.take();
        assert_eq!(sample(&mut p, &scene, 2100).0, 90.);
        assert_eq!(profile.take().animation_completed, 0);
        p.set_reduced_motion(true);
        assert_eq!(sample(&mut p, &scene, 2200).0, 0.);
        assert!(!p.animations.has_active_transform());
        assert!(!p.animations.is_paint_animating(2));
    }

    #[test]
    fn enter_uses_local_direction_and_yields_to_reduced_motion() {
        use glui_bytecode::KeyValueSpec as V;
        let mut scene = button(&[]);
        let mut raw = Style::default();
        let timing = TimingSpec::Tween(100, EasingSpec::Linear);
        for value in [V::Opacity(0), V::TranslateInline(20)] {
            raw.push(Default::default(), StyleValue::EnterFrom(value, timing));
        }
        raw.push(
            Default::default(),
            StyleValue::ExitTo(V::TranslateInline(8), timing),
        );
        scene.nodes[1].style = raw.into();
        scene.nodes[1].attrs.extra_mut().direction = "rtl".into();
        let mut p = Painter::default();
        p.prepare(&scene, SIZE, 1.);
        let v = p.presented(&p.nodes[&2]);
        assert_eq!((v.translate().0, v.opacity()), (-20., Some(0.)));
        assert_eq!(
            v.style.motion.as_ref().unwrap().exit_to[Translate.index()]
                .unwrap()
                .0,
            crate::app::style::ResolvedKeyValue::Inline(-8.)
        );
        p.advance(at(50));
        p.prepare(&scene, SIZE, 1.);
        let v = p.presented(&p.nodes[&2]);
        assert_eq!((v.translate().0, v.opacity()), (-10., Some(0.5)));
        p.set_reduced_motion(true);
        assert_eq!(p.presented(&p.nodes[&2]).translate(), (0., 0.));
        assert!(!p.animations.is_animating());
        let mut reduced = Painter::default();
        reduced.set_reduced_motion(true);
        reduced.prepare(&scene, SIZE, 1.);
        assert!(!reduced.animations.is_animating());
    }

    #[test]
    fn hover_samples_paint_and_hit_geometry_without_relayout_or_restarting() {
        let scene = button(&[
            (Background, "background", 0xff0000, 0x0000ff),
            (Opacity, "opacity", 100, 0),
            (Translate, "translate", 0, 200),
            (Scale, "scale", 100, 50),
        ]);
        let mut painter = Painter::default();
        let profile = FrameProfile::enabled();
        painter.set_profile(profile.clone());
        painter.prepare(&scene, SIZE, 1.);
        assert!(!painter.animations.is_animating());
        let origin = painter.rect(2).unwrap().center();
        painter.set_hover(Some(2));
        painter.prepare(&scene, SIZE, 1.);
        let style = Rc::clone(&painter.nodes[&2].style);
        assert_eq!(style.bg, Some(Color::from_rgb8(0, 0, 255)));
        let start = painter.presented(&painter.nodes[&2]);
        assert_eq!(start.bg(), Some(Color::from_rgb8(255, 0, 0)));
        assert_eq!(start.opacity(), Some(1.));
        assert_eq!(painter.rect(2).unwrap().center(), origin);
        assert!(painter.animations.is_animating());
        painter.prepare(&scene, SIZE, 1.);
        assert_eq!(profile.take().animation_tracks_started, 4);
        painter.advance(at(50));
        let mut list = PaintList::default();
        painter.paint_list(&scene, &mut list, SIZE, 1., Some(2), None, None);
        let mid = painter.rect(2).unwrap();
        assert_eq!(mid.width(), 60.);
        assert_eq!(mid.center().x, origin.x + 100.);
        assert_eq!(painter.hit(origin.x, origin.y), None);
        assert_eq!(painter.hit(mid.center().x, origin.y), Some(2));
        assert_eq!(
            painter.local_position(2, mid.center().x, origin.y),
            Some((40., 20.))
        );
        assert!(
            list.items
                .iter()
                .any(|i| matches!(i, PaintItem::Rect(_, c) if c.components == [0.5,0.,0.5,1.]))
        );
        assert!(list.items.iter().any(|i| matches!(i, PaintItem::PushOpacity { alpha: 0.5, bounds } if *bounds == mid.inflate(1.,1.))));
        assert!(Rc::ptr_eq(&style, &painter.nodes[&2].style));
        let c = profile.take();
        assert_eq!(
            (
                c.animation_tracks_sampled,
                c.presentation_geometry_updates,
                c.presentation_paint_updates
            ),
            (4, 1, 1)
        );
        assert_eq!(
            (
                c.taffy_solves,
                c.styles_written,
                c.explicit_dirty_marks,
                c.text_measured,
                c.text_shaped,
                c.nodes_styled,
                c.styles_decoded
            ),
            (0, 0, 0, 0, 0, 0, 0)
        );
        painter.advance(at(100));
        painter.prepare(&scene, SIZE, 1.);
        let end = painter.presented(&painter.nodes[&2]);
        assert_eq!(end.opacity(), Some(0.));
        assert_eq!(end.bg(), style.bg);
        assert_eq!(painter.rect(2).unwrap().center().x, origin.x + 200.);
        assert_eq!(painter.rect(2).unwrap().width(), 40.);
        assert!(!painter.animations.is_animating());
        assert_eq!(profile.take().animation_completed, 4);
    }

    fn hover_pixels(painter: &mut Painter, scene: &Scene) -> Vec<u8> {
        use anyrender::ImageRenderer;
        use anyrender_vello_cpu::VelloCpuImageRenderer;
        let mut pixels = Vec::new();
        VelloCpuImageRenderer::new(SIZE.0, SIZE.1).render_to_vec(
            |target| painter.paint(scene, target, SIZE, 1., Some(2), None, None),
            &mut pixels,
        );
        pixels
    }

    #[test]
    fn unrelated_translation_preserves_inherited_ink_icon_cache() {
        let mut scene = button(&[(Translate, "translate", 0, 20)]);
        let mut icon = node(3, Kind::Column, Some(0), &[("width", 32), ("height", 32)]);
        icon.attrs.extra_mut().image = "icon:check".into();
        scene.nodes.push(icon);
        scene.reindex();
        let mut p = Painter::default();
        p.prepare(&scene, SIZE, 1.);
        p.set_hover(Some(2));
        p.prepare(&scene, SIZE, 1.);
        assert!(!p.nodes[&3].style.local_ink);
        let mut commands = None;
        for ms in [25, 50, 75] {
            p.advance(at(ms));
            hover_pixels(&mut p, &scene);
            assert!(p.animations.has_active_transform());
            assert!(!p.animations.has_active_ink());
            let cached = p.nodes[&3].fragment.borrow();
            let recorded = &cached.as_ref().unwrap().2.commands;
            assert!(!recorded.is_empty());
            assert_eq!(
                *commands.get_or_insert(recorded.as_ptr()),
                recorded.as_ptr()
            );
        }
    }

    #[test]
    fn opacity_paints_directly_until_settled() {
        let panel = |from, to| {
            let mut scene = button(&[
                (Opacity, "opacity", from, to),
                (Background, "background", 0xff0000, 0xff0000),
            ]);
            scene.nodes[1].kind = Kind::Column;
            scene
        };
        let reference = hover_pixels(&mut Painter::default(), &panel(50, 50));
        for (target, ms) in [(0, 50), (50, 100)] {
            let scene = panel(100, target);
            let mut p = Painter::default();
            p.prepare(&scene, SIZE, 1.);
            p.set_hover(Some(2));
            p.prepare(&scene, SIZE, 1.);
            p.advance(at(ms));
            assert!(hover_pixels(&mut p, &scene) == reference);
            assert_eq!(p.nodes[&2].fragment.borrow().is_some(), ms == 100);
            assert!(!p.animations.has_active_transform());
            assert!(!p.animations.has_active_ink());
        }
    }

    #[test]
    fn batch_motion_inherits_active_transforms_and_clears_at_rest() {
        use super::list::MotionHint::*;
        for (property, expected) in [
            ((Translate, "translate", 0, 20), PureTranslate),
            ((Scale, "scale", 100, 80), GeneralTransform),
            ((Rotate, "rotate", 0, 15), GeneralTransform),
            ((Opacity, "opacity", 100, 80), Static),
        ] {
            let mut scene = button(&[property]);
            scene.nodes[1].kind = Kind::Column;
            let box_style = [("width", 20), ("height", 20), ("background", 0xff0000)];
            scene.nodes.push(node(3, Kind::Column, Some(1), &box_style));
            scene.nodes.push(node(4, Kind::Column, Some(2), &box_style));
            let mut popup = node(
                6,
                Kind::Column,
                Some(1),
                &[
                    ("position", 1),
                    ("width", 12),
                    ("height", 12),
                    ("background", 0xff00),
                ],
            );
            popup.attrs.extra_mut().role = "listbox".into();
            scene.nodes.push(popup);
            let mut overlay = node(7, Kind::Column, Some(1), &box_style);
            scene.nodes[1].attrs.id = "trigger".into();
            let mut budget =
                crate::app::budget::Budget::new(1, crate::app::budget::retained_bytes(&overlay))
                    .unwrap();
            overlay
                .attrs
                .set(
                    "anchor",
                    "bottom,start,4,8,true,true,id:trigger",
                    &mut budget,
                )
                .unwrap();
            scene.nodes.push(overlay);
            scene.nodes.push(node(5, Kind::Column, Some(0), &box_style));
            scene.reindex();
            let mut painter = Painter::default();
            let mut list = PaintList::default();
            painter.prepare(&scene, SIZE, 1.);
            painter.set_hover(Some(2));
            painter.prepare(&scene, SIZE, 1.);
            for (ms, hint) in [(50, expected), (100, Static)] {
                painter.advance(at(ms));
                painter.paint_list(&scene, &mut list, SIZE, 1., Some(2), None, None);
                for (id, motion) in [(3, hint), (4, hint), (5, Static), (6, hint), (7, Static)] {
                    let mut batches = list.batches.iter().filter(|b| b.node_id == Some(id));
                    assert_eq!(batches.next().unwrap().motion, motion);
                    assert!(batches.all(|batch| batch.motion == motion));
                }
            }
        }
    }

    #[test]
    fn zero_scale_culls_hits_and_restores_on_reverse() {
        let scene = button(&[(Scale, "scale", 100, 0), (Rotate, "rotate", 0, 180)]);
        let mut painter = Painter::default();
        painter.prepare(&scene, SIZE, 1.);
        let (x, y) = painter.center(2);
        painter.set_hover(Some(2));
        painter.prepare(&scene, SIZE, 1.);
        painter.advance(at(50));
        painter.prepare(&scene, SIZE, 1.);
        assert!((painter.rect(2).unwrap().width() - 20.).abs() < 0.001);
        assert_eq!(painter.hit(x, y), Some(2));
        painter.advance(at(100));
        painter.prepare(&scene, SIZE, 1.);
        assert_eq!(painter.hit(x, y), None);
        assert_eq!(painter.local_position(2, x, y), None);
        painter.set_hover(None);
        painter.prepare(&scene, SIZE, 1.);
        assert_eq!(painter.local_position(2, x, y), None);
        painter.advance(at(150));
        painter.prepare(&scene, SIZE, 1.);
        assert_eq!(painter.hit(x, y), Some(2));
    }

    #[test]
    fn animated_ink_inherits_but_stops_at_explicit_text_and_span_colors() {
        let mut scene = button(&[(TextColor, "text_color", 0xff0000, 0x0000ff)]);
        let mut rich = node(3, Kind::Text, Some(1), &[]);
        rich.text = "AB".into();
        rich.attrs.extra_mut().spans = "v1;1;1,#16711935".into();
        let mut explicit = node(4, Kind::Text, Some(1), &[("text_color", 0x0000ff)]);
        explicit.text = "C".into();
        scene.nodes.extend([rich, explicit]);
        scene.reindex();
        let mut painter = Painter::default();
        let profile = FrameProfile::enabled();
        painter.set_profile(profile.clone());
        painter.prepare(&scene, SIZE, 1.);
        painter.set_hover(Some(2));
        painter.prepare(&scene, SIZE, 1.);
        profile.take();
        painter.advance(at(50));
        let mut list = PaintList::default();
        painter.paint_list(&scene, &mut list, SIZE, 1., Some(2), None, None);
        assert!(painter.animations.has_active_ink());
        assert!(!painter.animations.has_active_transform());
        for color in [
            Color::new([0.5, 0., 0.5, 1.]),
            Color::from_rgb8(0, 255, 0),
            Color::from_rgb8(0, 0, 255),
        ] {
            assert!(
                list.runs.iter().any(|run| run.color == color),
                "missing {color:?}"
            );
        }
        let c = profile.take();
        assert_eq!(
            (
                c.text_measured,
                c.text_shaped,
                c.taffy_solves,
                c.presentation_paint_updates
            ),
            (0, 0, 0, 1)
        );
        painter.advance(at(100));
        assert!(!painter.animations.has_active_ink());
    }

    #[test]
    fn tight_opacity_includes_overflow_and_shadow_under_transformed_parent() {
        let mut scene = button(&[(Opacity, "opacity", 100, 50)]);
        scene.nodes[0] = node(1, Kind::Column, None, &[("translate", 100)]);
        let mut raw = Style::default();
        for (name, args) in [
            ("width", [20, 0, 0, 0]),
            ("height", [20, 0, 0, 0]),
            ("translate", [70, 10, 0, 0]),
            ("shadow", [4, 4, 5, 0]),
        ] {
            raw.property(StyleRule::default(), name, args).unwrap();
        }
        let mut child = node(3, Kind::Column, Some(1), &[]);
        child.style = raw.into();
        scene.nodes.push(child);
        scene.reindex();
        let mut painter = Painter::default();
        let size = (1920, 1080);
        painter.prepare(&scene, size, 1.);
        painter.set_hover(Some(2));
        painter.prepare(&scene, size, 1.);
        painter.advance(at(50));
        let mut list = PaintList::default();
        painter.paint_list(&scene, &mut list, size, 1., Some(2), None, None);
        let card = painter.rect(2).unwrap();
        assert_eq!(card.size(), kurbo::Size::new(80., 40.));
        let shadow = painter.rect(3).unwrap().inflate(10., 10.) + Vec2::new(4., 4.);
        let expected = card.union(shadow).inflate(1., 1.).intersect(painter.bounds);
        assert!(list.items.iter().any(
            |i| matches!(i, PaintItem::PushOpacity { alpha: 0.75, bounds } if *bounds == expected)
        ));
    }

    #[test]
    fn unmount_removes_tracks_and_does_not_animate_reused_slots() {
        let mut scene = button(&[
            (Background, "background", 0, 0xffffff),
            (Scale, "scale", 100, 50),
        ]);
        let mut painter = Painter::default();
        let profile = FrameProfile::enabled();
        painter.set_profile(profile.clone());
        painter.prepare(&scene, SIZE, 1.);
        painter.set_hover(Some(2));
        painter.prepare(&scene, SIZE, 1.);
        painter.advance(at(50));
        scene.nodes[1].id = 3;
        scene.reindex();
        painter.structure_changed(&scene);
        painter.prepare(&scene, SIZE, 1.);
        assert!(!painter.animations.is_animating());
        assert!(!painter.animations.has_presentation());
        assert_eq!(painter.rect(3).unwrap().width(), 80.);
        assert_eq!(profile.take().animation_tracks_cancelled, 2);
    }
}

use super::list::{ClipShape, PaintItem, PaintList, VectorSource};

use super::fixtures::{node, parity};

#[test]
fn opaque_border_balances_outer_coverage_and_inner_seams() {
    use anyrender::ImageRenderer;
    use anyrender_vello_cpu::VelloCpuImageRenderer;

    let mut renderer = VelloCpuImageRenderer::new(64, 40);
    let mut render = |shape, style: &Resolved, scale| {
        let mut pixels = Vec::new();
        renderer.reset();
        renderer.render_to_vec(
            |target| {
                decorations::paint_box(
                    target,
                    shape,
                    Presented {
                        style,
                        overrides: None,
                        clip: None,
                    },
                    Affine::IDENTITY,
                    scale,
                    false,
                )
            },
            &mut pixels,
        );
        pixels
    };
    for corners in [CornerShape::Round, CornerShape::Continuous] {
        let radius = if corners == CornerShape::Round {
            16.
        } else {
            11.
        };
        let shape = BoxShape::new(Rect::new(4., 4., 60., 36.).to_rounded_rect(radius), corners);
        let mut style = Resolved::default();
        style.bg = Some(Color::WHITE);
        style.border_colors = [Some(Color::WHITE); 4];
        let reference = render(shape, &style, 1.);
        for (width, scale, tolerance) in [(-1., 2., 25), (1., 1.75, 25), (2., 1., 5), (8., 1., 5)] {
            style.border = [width; 4];
            if corners == CornerShape::Continuous {
                style.gradient = Some((Color::BLACK, Color::from_rgb8(32, 0, 0), 45));
            }
            let pixels = render(shape, &style, scale);
            for (i, (p, single)) in pixels
                .chunks_exact(4)
                .zip(reference.chunks_exact(4))
                .enumerate()
            {
                // A second outer fill adds up to 64 alpha levels; a fill
                // stopped at the inner contour loses as many at the join.
                assert!(
                    p[3].abs_diff(single[3]) <= tolerance,
                    "{corners:?} {width}@{scale} pixel {i}: {p:?} vs {single:?}"
                );
                if single[3] < 245 && width > 0. {
                    assert!(p[3].saturating_sub(p[1]) <= tolerance, "dark bleed: {p:?}");
                }
            }
        }
    }
}

#[test]
fn partial_borders_preserve_translucent_corners_and_unbordered_shoulders() {
    let rect = Rect::new(0., 0., 40., 24.);
    let mut style = Resolved::default();
    style.bg = Some(Color::BLACK);
    let paint = |shape, style: &Resolved| {
        let mut list = PaintList::default();
        decorations::paint_box(
            &mut list,
            shape,
            Presented {
                style,
                overrides: None,
                clip: None,
            },
            Affine::IDENTITY,
            1.,
            true,
        );
        list
    };
    for corners in [CornerShape::Round, CornerShape::Continuous] {
        let shape = BoxShape::new(rect.to_rounded_rect(10.), corners);
        for opaque in 0..4 {
            style.border_colors = std::array::from_fn(|i| {
                Some(Color::WHITE.with_alpha(if i < opaque { 1. } else { 0.5 }))
            });
            for other in [2., 0.] {
                style.border = std::array::from_fn(|i| if i < opaque { 2. } else { other });
                let list = paint(shape, &style);
                assert!(matches!(list.items[..],
                    [PaintItem::RoundedRect(bg, _), PaintItem::RoundedRect(press, _), ..]
                    if bg == shape && press == shape));
            }
        }
    }
    style.border_colors = [Some(Color::WHITE); 4];
    style.border_colors[3] = Some(Color::WHITE.with_alpha(0.5));
    style.border = [2., 0., 1., 2.];
    let list = paint(BoxShape::rect(rect), &style);
    assert!(matches!(list.items[0], PaintItem::Rect(r, _) if r == Rect::new(0., 1., 40., 23.5)));
    style.high_contrast = true;
    style.border = [2.; 4];
    style.gradient = Some((Color::BLACK, Color::WHITE, 90));
    let tiny = BoxShape::new(
        Rect::new(0., 0., 2., 2.).to_rounded_rect(1.),
        CornerShape::Continuous,
    );
    let list = paint(tiny, &style);
    assert!(matches!(list.items[..], [PaintItem::Border(_)]));
    assert_eq!(list.borders[0].shape, tiny);
    use anyrender::ImageRenderer;
    let mut pixels = Vec::new();
    anyrender_vello_cpu::VelloCpuImageRenderer::new(2, 2)
        .render_to_vec(|target| list.lower_to(target), &mut pixels);
    assert!(pixels.chunks_exact(4).all(|p| p[0] == 0 && p[3] > 0));
}

#[test]
fn inset_shadows_and_press_follow_the_fill_but_outsets_keep_the_receiver() {
    use crate::app::style::ShadowLayer;
    use anyrender::BoxShadowKind;
    let shape = BoxShape::round(Rect::new(0., 0., 60., 40.).to_rounded_rect(8.));
    let mut style = Resolved::default();
    style.gradient = Some((Color::BLACK, Color::WHITE, 90));
    style.border = [4., 8., 2., 3.];
    style.border_colors = [Some(Color::BLACK); 4];
    style.shadows = [false, true]
        .map(|inset| ShadowLayer {
            offset: Vec2::new(0., 2.),
            inset,
            color: Color::BLACK,
            spread: 0.,
            blur: 0.,
        })
        .into();
    let mut list = PaintList::default();
    decorations::paint_box(
        &mut list,
        shape,
        Presented {
            style: &style,
            overrides: None,
            clip: None,
        },
        Affine::IDENTITY,
        1.,
        true,
    );
    let fill = list.gradients[0].0;
    assert_eq!(fill.rect(), Rect::new(1., 1., 59., 39.));
    assert_eq!(list.shadows[0].shape, shape);
    assert_eq!(list.shadows[0].kind, BoxShadowKind::Outset);
    assert_eq!(list.shadows[1].shape, fill);
    assert!(
        list.items
            .iter()
            .any(|item| matches!(item, PaintItem::RoundedRect(r, _) if *r == fill))
    );
}

#[test]
fn continuous_decorations_match_direct_cpu_pixels() {
    use super::list::Target;
    use crate::app::style::ShadowLayer;
    use BoxShadowKind::*;
    use anyrender::{BoxShadowKind, ImageRenderer};
    use anyrender_vello_cpu::VelloCpuImageRenderer;

    #[derive(Clone, Copy, Debug)]
    enum Case {
        Fill,
        Gradient,
        Uniform,
        Sides,
        Ring(f64),
        Shadow(BoxShadowKind, f64),
        NestedClip,
    }
    fn draw(target: &mut impl Target, case: Case) {
        let t = Affine::IDENTITY;
        let shape = BoxShape::new(
            Rect::new(16., 16., 112., 96.).to_rounded_rect(24.),
            CornerShape::Continuous,
        );
        let ink = Color::from_rgb8(19, 115, 220);
        match case {
            Case::Fill => target.rounded(t, shape, ink),
            Case::Gradient => target.gradient(t, shape, (ink, Color::WHITE, 42)),
            Case::Uniform => target.border(t, shape, [3.; 4], [ink; 4]),
            Case::Sides => target.border(
                t,
                shape,
                [1., 5., 4., 3.],
                [
                    ink,
                    Color::WHITE,
                    Color::BLACK,
                    Color::from_rgb8(255, 80, 25),
                ],
            ),
            Case::Ring(inset) => target.ring(t, shape, 3., ink, inset),
            Case::Shadow(kind, blur) => target.shadow(
                t,
                shape,
                &ShadowLayer {
                    offset: Vec2::new(2., 3.),
                    spread: 1.,
                    blur,
                    color: ink,
                    inset: kind == Inset,
                },
                1.25,
                kind,
            ),
            Case::NestedClip => {
                target.clip(t, ClipShape::RoundedRect(shape));
                target.clip(t, ClipShape::RoundedRect(shape + Vec2::new(8., -6.)));
                target.rect(t, shape.rect(), ink);
                target.pop_clip();
                target.pop_clip();
            }
        }
    }

    let mut renderer = VelloCpuImageRenderer::new(128, 112);
    for case in [
        Case::Fill,
        Case::Gradient,
        Case::Uniform,
        Case::Sides,
        Case::Ring(1.),
        Case::Ring(-5.),
        Case::Shadow(Outset, 0.),
        Case::Shadow(Inset, 0.),
        Case::Shadow(OutsetUnclipped, 0.),
        Case::Shadow(Outset, 6.),
        Case::Shadow(Inset, 6.),
        Case::Shadow(OutsetUnclipped, 6.),
        Case::NestedClip,
    ] {
        let mut list = PaintList::default();
        draw(&mut list, case);
        let mut direct = Vec::new();
        let mut lowered = Vec::new();
        renderer.render_to_vec(|scene| draw(scene, case), &mut direct);
        renderer.reset();
        renderer.render_to_vec(|scene| list.lower_to(scene), &mut lowered);
        renderer.reset();
        assert!(direct == lowered, "{case:?}");
        assert!(direct.chunks_exact(4).any(|p| p[3] > 0), "{case:?}");
        let alpha = |x: usize, y: usize| direct[(128 * y + x) * 4 + 3];
        let solid = matches!(
            case,
            Case::Fill | Case::Gradient | Case::NestedClip | Case::Shadow(OutsetUnclipped, _)
        );
        assert_eq!(alpha(64, 56), if solid { 255 } else { 0 }, "{case:?}");
        if matches!(case, Case::NestedClip) {
            assert_eq!(alpha(20, 56), 0);
            assert_eq!(alpha(64, 94), 0);
        }
    }
}

#[test]
fn continuous_shoulders_clip_panel_and_full_bleed_child_hits() {
    let mut scene = Scene {
        nodes: vec![
            node(1, Kind::Column, None, &[]),
            node(
                2,
                Kind::Column,
                Some(0),
                &[
                    ("width", 100),
                    ("height", 100),
                    ("radius", 24),
                    ("corner_shape", 1),
                    ("overflow", 1),
                ],
            ),
            node(3, Kind::Column, Some(1), &[("width", 100), ("height", 100)]),
        ],
        ..Default::default()
    };
    scene.reindex();
    let mut painter = Painter::default();
    painter.prepare(&scene, (160, 160), 1.);
    let panel = painter.rect(2).unwrap();
    assert_eq!(painter.rect(3), Some(panel));
    // At the circular tangent the continuous shoulder still cuts into the box.
    let x = panel.x0 + 24.;
    let y = panel.y0 + 0.1;
    assert!(BoxShape::round(panel.to_rounded_rect(24.)).contains(Point::new(x, y)));
    assert_eq!(painter.hit_node(x, y), Some(1));
    assert_eq!(painter.hit_node(x, panel.y0 + 0.5), Some(3));
}

#[test]
fn continuous_panel_repaints_shoulders_and_matches_direct_cpu_paint() {
    let mut raw = glui_bytecode::Style::default();
    let base = StyleRule::default();
    for (name, args) in [
        ("width", [100, 0, 0, 0]),
        ("height", [100, 0, 0, 0]),
        ("radius", [20, 0, 0, 0]),
        ("background", [0xffffff, 0, 0, 0]),
        ("border", [2, 0x111111, 0, 0]),
        ("ring", [2, 1, 0x225588ff, 0]),
        ("shadow", [0, 3, 4, 0x333333]),
        ("overflow", [1, 0, 0, 0]),
    ] {
        raw.property(base, name, args).unwrap();
    }
    let mut panel = node(2, Kind::Column, Some(0), &[]);
    panel.style = (&raw).into();
    let mut scene = Scene {
        nodes: vec![
            node(1, Kind::Column, None, &[]),
            panel,
            node(
                3,
                Kind::Column,
                Some(1),
                &[("height", 96), ("background", 0xffcc00)],
            ),
        ],
        ..Default::default()
    };
    scene.reindex();
    let mut painter = Painter::default();
    let round = pixels(&mut painter, &scene);
    let runs = painter.layout_runs;
    raw.property(base, "corner_shape", [1, 0, 0, 0]).unwrap();
    scene.nodes[1].style = raw.into();
    painter.mark_changed(2, false);
    let continuous = pixels(&mut painter, &scene);
    assert_eq!(painter.layout_runs, runs);
    let rect = painter.rect(2).unwrap();
    let shoulder = (rect.y0 as usize * 160 + rect.x0 as usize + 16) * 4;
    assert_ne!(
        &round[shoulder..shoulder + 32],
        &continuous[shoulder..shoulder + 32]
    );

    let list = parity(&mut painter, &scene, (160, 160), 1., None, None);
    assert!(list.items.iter().any(|item| matches!(
        item, PaintItem::RoundedRect(shape, _) if shape.is_continuous()
    )));
    assert!(list.items.iter().any(|item| matches!(
        item, PaintItem::PushClip(ClipShape::RoundedRect(shape)) if shape.is_continuous()
    )));
    assert!(list.borders[0].shape.is_continuous());
    assert!(list.rings[0].shape.is_continuous());
    assert!(list.shadows[0].shape.is_continuous());
}

#[test]
fn typed_decorations_clips_and_overlapping_opacity_match_cached_paint() {
    use glui_bytecode::Utility::*;
    for blurred_inset in [false, true] {
        let mut style = glui_bytecode::Style::default();
        let base = StyleRule::default();
        for (name, args) in [
            ("width", [110, 0, 0, 0]),
            ("height", [100, 0, 0, 0]),
            ("corners", [17, 3, 10, 6]),
            ("gradient_rgba", [0xff7799ff, 0x2299ffff, 41, 0]),
            ("border_top", [-1, 0x777777, 0, 0]),
            ("border_right", [3, 0x336699, 0, 0]),
            ("border_bottom", [4, 0xaabbcc, 0, 0]),
            ("border_left", [2, 0x337700, 0, 0]),
            ("opacity", [61, 0, 0, 0]),
            ("rotate", [11, 0, 0, 0]),
            ("overflow", [1, 0, 0, 0]),
            ("ring", [2, 1, 0x112233ff, 0]),
        ] {
            style.property(base, name, args).unwrap();
        }
        style
            .shadow_layer(base, Outset, [-2, 4, 7, 2], 0x30304477)
            .unwrap();
        style
            .shadow_layer(base, Contact, [0, 2, 0, 0], 0x33333344)
            .unwrap();
        style
            .shadow_layer(
                base,
                InsetShadow,
                if blurred_inset {
                    [2, -3, 6, 2]
                } else {
                    [0, 2, 0, 0]
                },
                0x22443388,
            )
            .unwrap();
        let mut panel = node(2, Kind::Column, Some(0), &[]);
        panel.style = style.into();
        let mut scene = Scene {
            nodes: vec![
                node(1, Kind::Column, None, &[]),
                panel,
                node(
                    3,
                    Kind::Column,
                    Some(1),
                    &[
                        ("overflow", 1),
                        ("width", 85),
                        ("height", 70),
                        ("background", 0x445588),
                    ],
                ),
                node(
                    4,
                    Kind::Button,
                    Some(2),
                    &[
                        ("width", 96),
                        ("height", 62),
                        ("radius", 8),
                        ("background", 0x7799cc),
                    ],
                ),
                node(
                    5,
                    Kind::Column,
                    Some(2),
                    &[
                        ("position", 1),
                        ("left", 35),
                        ("top", 19),
                        ("width", 60),
                        ("height", 56),
                        ("background", 0x225588),
                    ],
                ),
            ],
            ..Default::default()
        };
        scene.reindex();
        let mut painter = Painter::default();
        painter.set_focus_visible(true);
        painter.set_system_high_contrast(blurred_inset);
        let list = parity(&mut painter, &scene, (200, 200), 1.25, Some(4), Some(4));
        let c = list.census();
        assert_eq!(
            (c.gradients, c.shadows, c.opacity, c.icons, c.canvases),
            (1, 3, 1, 0, 0)
        );
        assert!(
            c.rects >= 2 && c.rounded >= 1 && c.rounded_clips >= 2 && c.rings >= 2,
            "{c:?}"
        );
        assert_eq!(list.borders[0].widths, [1., 3., 5., 2.]);
        assert!(
            list.batches
                .iter()
                .any(|b| b.node_id == Some(2) && b.transform.as_coeffs()[1] != 0.)
        );
        assert!(list.items.iter().any(|i|matches!(i,PaintItem::PushClip(ClipShape::RoundedRect(r)) if r.radii().top_left!=r.radii().bottom_left)));
    }
}

#[test]
fn transparent_nested_clips_keep_rect_fast_path_and_rounded_isolation() {
    let mut root = node(1, Kind::Column, None, &[]);
    root.attrs.extra_mut().transparent = true;
    let mut scene = Scene {
        nodes: vec![
            root,
            node(
                2,
                Kind::Column,
                Some(0),
                &[("width", 112), ("height", 100), ("overflow", 1)],
            ),
            node(
                3,
                Kind::Column,
                Some(1),
                &[
                    ("width", 128),
                    ("height", 72),
                    ("overflow", 1),
                    ("rotate", 12),
                    ("radius", 14),
                    ("opacity", 75),
                ],
            ),
            node(
                4,
                Kind::Row,
                Some(2),
                &[("width", 144), ("height", 92), ("background", 0x5588cc)],
            ),
        ],
        ..Default::default()
    };
    scene.reindex();
    let mut painter = Painter::default();
    let mut list = PaintList::default();
    painter.paint_list(&scene, &mut list, (160, 160), 1., None, None, None);
    assert!(painter.nodes[&3].fragment.borrow().is_none());
    assert!(list.clear.is_none());
    let clips: Vec<_> = list
        .items
        .iter()
        .filter_map(|item| match item {
            PaintItem::PushClip(shape) => Some(shape),
            _ => None,
        })
        .collect();
    assert!(matches!(
        clips.as_slice(),
        [ClipShape::Rect(_), ClipShape::RoundedRect(_)]
    ));
    parity(&mut painter, &scene, (160, 160), 1., None, None);
    assert!(painter.nodes[&3].fragment.borrow().is_some());
}

#[test]
fn typed_editor_selection_caret_preedit_and_rich_text() {
    for mode in ["multiline", "password"] {
        let mut input = node(2, Kind::Input, Some(0), &[("width", 132), ("height", 80)]);
        input.attrs.extra_mut().mode = mode.into();
        input.text = if mode == "multiline" {
            "first\nsecond"
        } else {
            "password"
        }
        .into();
        let mut rich = node(3, Kind::Text, Some(0), &[("width", 140), ("height", 36)]);
        rich.text = "Bold italic".into();
        rich.attrs.extra_mut().spans = "v1;5,b,u,@accent;6,i,s,@danger".into();
        let mut scene = Scene {
            nodes: vec![node(1, Kind::Column, None, &[]), input, rich],
            ..Default::default()
        };
        scene.reindex();
        let mut painter = Painter::default();
        painter.set_focus(Some(2));
        painter.set_selection(2, 1, 8);
        let selected = parity(&mut painter, &scene, (180, 160), 1., Some(2), None);
        let c = selected.census();
        assert!(
            c.lines >= 2 && c.runs >= 3 && c.rect_clips >= 2 && c.rects >= 1,
            "{c:?}"
        );
        assert!(
            selected
                .runs
                .iter()
                .any(|run| run.color != selected.runs[0].color)
        );
        painter.set_selection(2, 1, 1);
        let caret = parity(&mut painter, &scene, (180, 160), 1., Some(2), None);
        assert!(painter.caret_rect(2).is_some());
        assert!(caret.census().rounded < c.rounded);
        painter.set_preedit(2, "事".into(), Some(3));
        parity(&mut painter, &scene, (180, 160), 1., Some(2), None);
        if mode == "password" {
            assert_eq!(painter.preedit.as_ref().unwrap().combined, "•••••••••");
        }
    }
}

#[test]
fn typed_canvas_icons_and_storage_reuse() {
    let mut canvas = node(
        2,
        Kind::Column,
        Some(0),
        &[("width", 70), ("height", 70), ("radius", 6), ("rotate", 7)],
    );
    let source = "v1 logical\nclip evenodd M 0 0 L 60 0 L 55 60 Z\nfill nonzero linear 0 0 50 0 2 0 4278190335 1 65535 M 0 0 L 60 0 Q 50 55 4 32 Z\nstroke 5 round round radial 20 20 30 2 0 65535 1 4278190335 M 5 5 C 12 20 44 10 60 50\nend";
    crate::app::canvas::validate(source).unwrap();
    canvas.attrs.extra_mut().canvas = source.into();
    let mut scene = Scene {
        nodes: vec![node(1, Kind::Row, None, &[]), canvas],
        ..Default::default()
    };
    for (i, name) in ["check", "circle", "chevron_down", "more_horizontal"]
        .into_iter()
        .enumerate()
    {
        let mut icon = node(
            3 + i as u64,
            Kind::Column,
            Some(0),
            &[("width", 30), ("height", 32)],
        );
        icon.attrs.extra_mut().image = format!("icon:{name}");
        scene.nodes.push(icon);
    }
    scene.reindex();
    let mut painter = Painter::default();
    painter.set_diagnostic(Some("Diagnostic overlay".into()));
    let mut list = parity(&mut painter, &scene, (240, 160), 1., None, None);
    let c = list.census();
    assert_eq!((c.canvases, c.icons), (1, 4));
    assert!(c.runs > 0);
    let hash = |l: &PaintList| match l.vectors[0].source {
        VectorSource::Canvas { hash, .. } => hash,
        _ => panic!("not a canvas"),
    };
    let first = hash(&list);
    let capacities = |l: &PaintList| {
        [
            l.items.capacity(),
            l.batches.capacity(),
            l.gradients.capacity(),
            l.borders.capacity(),
            l.rings.capacity(),
            l.shadows.capacity(),
            l.runs.capacity(),
            l.glyphs.capacity(),
            l.coords.capacity(),
            l.images.capacity(),
            l.vectors.capacity(),
            l.sources.capacity(),
        ]
    };
    let before = capacities(&list);
    list.clear();
    assert!(
        list.items.is_empty()
            && list.glyphs.is_empty()
            && list.batches.is_empty()
            && list.sources.is_empty()
    );
    assert_eq!(capacities(&list), before);
    painter.paint_list(&scene, &mut list, (240, 160), 1., None, None, None);
    assert_eq!(capacities(&list), before);
    assert_eq!(list.census(), c);
    assert_eq!(hash(&list), first);
    scene.nodes[1].attrs.extra_mut().canvas = source.replace("stroke 5", "stroke 7");
    painter.invalidate(2);
    painter.paint_list(&scene, &mut list, (240, 160), 1., None, None, None);
    assert_ne!(hash(&list), first);
}

#[test]
fn typed_scrollbars_ellipsis_preview_and_modal_popup() {
    let scene = scroll_captions();
    let mut painter = Painter::default();
    painter.drag_ghost = Some(DragGhost {
        source: 4,
        position: Point::new(0., 50.),
        origin: Vec2::ZERO,
    });
    let list = parity(&mut painter, &scene, (160, 160), 1., None, None);
    assert!(list.census().rounded > 0 && list.census().opacity == 1);
    assert!(list.batches.iter().any(|b| {
        b.node_id == Some(5)
            && list.items[b.items.clone()]
                .iter()
                .any(|i| matches!(i, PaintItem::GlyphRun(_)))
    }));
    let mut trigger = node(2, Kind::Button, Some(0), &[("width", 80), ("height", 30)]);
    trigger.attrs.id = "open".into();
    let mut popup = node(
        3,
        Kind::Button,
        Some(0),
        &[("width", 84), ("height", 32), ("background", 0x22aaaa)],
    );
    let mut budget =
        crate::app::budget::Budget::new(1, crate::app::budget::retained_bytes(&popup)).unwrap();
    popup
        .attrs
        .set("anchor", "bottom,start,4,8,true,true,id:open", &mut budget)
        .unwrap();
    let mut scene = Scene {
        nodes: vec![node(1, Kind::Column, None, &[]), trigger, popup],
        ..Default::default()
    };
    scene.reindex();
    let list = parity(&mut Painter::default(), &scene, (180, 180), 1., None, None);
    assert!(list.batches.iter().any(|b| b.node_id == Some(3)));
    let mut backdrop = node(
        4,
        Kind::Column,
        Some(0),
        &[
            ("position", 1),
            ("width", 180),
            ("height", 180),
            ("background", 0x111111),
            ("opacity", 38),
        ],
    );
    backdrop.attrs.modal = true;
    scene.nodes.push(backdrop);
    scene.reindex();
    let list = parity(&mut Painter::default(), &scene, (180, 180), 1., None, None);
    assert!(list.census().opacity > 0);
}

impl Painter {
    fn visible_ids(&self) -> Vec<NodeId> {
        self.visible.iter().map(|entry| entry.id).collect()
    }
}

#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "assertion `left == right` failed")]
fn stale_slot_rejects_the_node_swapped_into_it() {
    let mut nodes = PaintedNodes::default();
    for id in [1, 2] {
        nodes.insert(id, PaintedNode::new());
    }
    let stale = nodes.slot(&1).unwrap();
    nodes.remove(&1);
    nodes.get_slot(stale, 1);
}

#[test]
fn dense_updates_and_swap_removals_preserve_identity() {
    let mut nodes = PaintedNodes::default();
    let mut ids = vec![91, 7, u64::MAX, 0, 52, 13, 48, 99];
    for &id in &ids {
        let mut item = PaintedNode::new();
        item.parent = Some(id);
        assert!(nodes.insert(id, item).is_none());
    }
    let mut replacement = PaintedNode::new();
    replacement.parent = Some(123);
    let old = nodes.insert(7, replacement).unwrap();
    assert_eq!(old.parent, Some(7));
    let slot = nodes.get_or_insert_with(7, || unreachable!());
    assert_eq!(nodes[slot].parent, Some(123));
    assert!(nodes.keys().copied().eq(ids.iter().copied()));

    // First, middle, last, then repeatedly evict the moved tail.
    for index in [0, 3, 5, 0, 0, 0, 0, 0] {
        let id = ids.swap_remove(index);
        let parent = |id| Some(if id == 7 { 123 } else { id });
        assert_eq!(nodes.remove(&id).unwrap().1.parent, parent(id));
        assert!(nodes.remove(&id).is_none());
        assert!(nodes.get_mut(&id).is_none());
        nodes.assert_consistent();
        assert!(nodes.keys().copied().eq(ids.iter().copied()));
        for &live in &ids {
            let slot = nodes.slot(&live).unwrap();
            assert_eq!(
                nodes[nodes.from_taffy(slot.to_taffy())].parent,
                parent(live)
            );
        }
    }
    assert!(nodes.is_empty());
}

#[test]
fn dense_compaction_reindexes_survivors_and_reuses_both_allocations() {
    let mut nodes = PaintedNodes::default();
    nodes.retain_compact(|_, _| unreachable!());
    nodes.assert_consistent();
    nodes.reserve(100);
    let capacities = (nodes.capacity(), nodes.index_capacity());
    for divisor in [1, 17, 101] {
        for id in 1..=100 {
            nodes.get_or_insert_with(id, PaintedNode::new);
        }
        nodes.retain_compact(|id, node| {
            node.parent = Some(id + 100);
            id % divisor == 0
        });
        nodes.assert_consistent();
        assert_eq!((nodes.capacity(), nodes.index_capacity()), capacities);
        for id in 1..=100 {
            assert_eq!(
                nodes.get(&id).and_then(|node| node.parent),
                (id % divisor == 0).then_some(id + 100)
            );
        }
    }
    assert!(nodes.is_empty());
}

#[test]
fn dense_capacity_limits_headroom_even_without_explicit_reservation() {
    let mut nodes = PaintedNodes::default();
    nodes.reserve(17);
    assert_eq!(nodes.capacity(), 19);
    for id in 0..19 {
        nodes.insert(id, PaintedNode::new());
    }
    nodes.get_or_insert_with(19, PaintedNode::new);
    assert_eq!(nodes.capacity(), 22);
    for id in 20..23 {
        nodes.insert(id, PaintedNode::new());
    }
    assert_eq!(nodes.capacity(), 25);
    nodes.reserve(3);
    assert_eq!(nodes.capacity(), 29);
    nodes.reserve(100);
    assert_eq!(nodes.capacity(), 123);
    nodes.reserve(crate::app::MAX_NODES - nodes.len() - 1);
    nodes.reserve(crate::app::MAX_NODES - nodes.len());
    assert_eq!(nodes.capacity(), crate::app::MAX_NODES);
}

#[test]
#[cfg(target_arch = "x86_64")]
fn m0_type_sizes() {
    use crate::app::{Attributes, fragment::Row};

    println!("Node: {} bytes", size_of::<Node>());
    println!("taffy::Cache: {} bytes", size_of::<taffy::Cache>());
    println!("Attributes: {} bytes", size_of::<Attributes>());
    println!(
        "ExtraAttributes: {} bytes",
        size_of::<crate::app::events::ExtraAttributes>()
    );
    assert!(size_of::<Node>() <= 240);
    assert!(size_of::<Attributes>() <= 64);

    let sizes = [
        ("Row", size_of::<Row>(), 40),
        ("Option<Row>", size_of::<Option<Row>>(), 40),
        (
            "PaintedNode",
            size_of::<PaintedNode>(),
            616 + size_of::<layout::SolverState>(),
        ),
        (
            "SolverState",
            size_of::<layout::SolverState>(),
            216 + size_of::<taffy::Cache>(),
        ),
        ("Label", size_of::<Label>(), 16),
        ("TextBlock", size_of::<TextBlock>(), 328),
        ("TextLayout", text::TEXT_LAYOUT_BYTES, 16),
        ("Resolved", size_of::<Resolved>(), 624),
        ("InheritedKey", size_of::<InheritedKey>(), 112),
        (
            "parley::Layout<Option<Color>>",
            size_of::<Layout<Option<Color>>>(),
            520,
        ),
        ("taffy::Style", size_of::<taffy::Style>(), 552),
        ("taffy::Layout", size_of::<taffy::Layout>(), 92),
        ("Slot", size_of::<Slot>(), 4),
    ];
    for (name, bytes, _) in sizes {
        println!("{name}: {bytes} bytes");
    }
    for (name, bytes, baseline) in sizes {
        assert_eq!(bytes, baseline, "{name}");
    }
}

#[test]
fn incremental_replacement_distinguishes_union_from_live_peak() {
    let mut scene = Scene {
        nodes: vec![
            node(1, Kind::Column, None, &[]),
            node(2, Kind::Text, Some(0), &[]),
            node(3, Kind::Text, Some(0), &[]),
        ],
        ..Default::default()
    };
    scene.reindex();
    let mut painter = Painter::default();
    let profile = crate::app::FrameProfile::enabled();
    painter.set_profile(profile.clone());
    painter.prepare(&scene, (300, 160), 1.);
    profile.take();
    scene.nodes[1].id = 4;
    scene.nodes.push(node(5, Kind::Text, Some(0), &[]));
    scene.reindex();
    painter.structure_changed(&scene);
    painter.prepare(&scene, (300, 160), 1.);
    let c = profile.take();
    assert_eq!(
        (c.sync_live_before, c.sync_removed, c.sync_inserted),
        (3, 1, 2)
    );
    assert_eq!(c.sync_reused, c.sync_live_before - c.sync_removed);
    assert_eq!(c.sync_inserted, painter.nodes.len() as u64 - c.sync_reused);
    assert_eq!(c.sync_peak_union, c.sync_live_before + c.sync_inserted);
    assert_eq!(c.sync_peak_live, 4);
    assert_eq!(c.sync_taffy_len, 4);
    assert_eq!((c.children_detached, c.children_attached), (2, 3));
}

fn flat_scene(first: NodeId, len: NodeId) -> Scene {
    let mut scene = Scene::default();
    scene.nodes.push(node(first, Kind::Column, None, &[]));
    scene.nodes.extend(
        (first + 1..first + len).map(|id| node(id, Kind::Column, Some(0), &[("height", 12)])),
    );
    scene
}

fn sync_and_compare(
    painter: &mut Painter,
    scene: &mut Scene,
) -> crate::app::profile::StageCounters {
    scene.reindex();
    let profile = crate::app::FrameProfile::enabled();
    painter.set_profile(profile.clone());
    painter.structure_changed(scene);
    painter.prepare(scene, (300, 160), 1.);
    painter.assert_fresh(scene, (300, 160), 1.);
    profile.take()
}

#[test]
fn same_slot_replacement_invalidates_cached_ancestors() {
    let mut painter = Painter::default();
    let mut scene = flat_scene(1, 3);
    scene.nodes[1] = node(2, Kind::Column, Some(0), &[]);
    scene.nodes[2].parent = Some(1);
    sync_and_compare(&mut painter, &mut scene);
    let slot = painter.order_slots[2];
    let old_height = painter.nodes[&2].rect.height();
    scene.nodes[2] = node(4, Kind::Column, Some(1), &[("height", 48)]);
    sync_and_compare(&mut painter, &mut scene);
    assert_eq!(painter.nodes.slot(&4), Some(slot));
    assert!(painter.nodes[&2].rect.height() > old_height);
}

#[test]
fn sliding_window_preserves_retained_slots_and_intrinsic_measurements() {
    let mut scene = flat_scene(1, 11);
    for child in &mut scene.nodes[1..] {
        child.kind = Kind::Text;
        child.text = "retained".into();
    }
    let mut painter = Painter::default();
    sync_and_compare(&mut painter, &mut scene);
    let retained = painter.order_slots[5..].to_vec();
    scene.nodes.drain(1..5);
    scene
        .nodes
        .extend((12..16).map(|id| node(id, Kind::Column, Some(0), &[("height", 12)])));
    let c = sync_and_compare(&mut painter, &mut scene);
    assert_eq!(painter.order_slots[1..7], retained);
    assert_eq!(c.text_intrinsic_probes, 0);
    scene.nodes.drain(1..4);
    scene.nodes.push(node(16, Kind::Column, Some(0), &[]));
    sync_and_compare(&mut painter, &mut scene);
}

#[test]
fn compaction_and_swap_removal_relocate_hoisted_grid_children() {
    for count in [1, 512] {
        let mut painter = Painter::default();
        let mut scene = flat_scene(1, count + 1);
        let grid = scene.nodes.len();
        scene.nodes.push(node(
            900,
            Kind::Column,
            Some(0),
            &[("layout", 3), ("height", 60)],
        ));
        scene.nodes.push(node(
            901,
            Kind::Column,
            Some(grid),
            &[
                ("position", 1),
                ("span", 2),
                ("left", 7),
                ("width", 40),
                ("height", 20),
            ],
        ));
        sync_and_compare(&mut painter, &mut scene);
        let old = painter.nodes.slot(&901).unwrap();
        scene.nodes.drain(1..grid);
        scene.nodes[2].parent = Some(1);
        let c = sync_and_compare(&mut painter, &mut scene);
        assert_eq!(c.sync_taffy_rebuilt, u64::from(count == 512));
        let slot = painter.nodes.slot(&901).unwrap();
        assert_ne!(old, slot);
        let grid = &painter.nodes[&900].solver;
        assert!(matches!(grid.detailed, taffy::DetailedLayoutInfo::Grid(_)));
        assert_eq!(grid.hoisted, [slot]);
        assert_eq!(painter.nodes[slot].location.x, 7.);
        assert_eq!(sync_and_compare(&mut painter, &mut scene).taffy_solves, 0);
        scene.nodes.pop();
        sync_and_compare(&mut painter, &mut scene);
        assert!(painter.nodes[&900].solver.hoisted.is_empty());
        assert!(matches!(
            painter.nodes[&900].solver.detailed,
            taffy::DetailedLayoutInfo::None
        ));
    }
}

#[test]
fn fractional_grid_reorder_and_resize_preserve_unrounded_layout() {
    let mut painter = Painter::default();
    let mut scene = flat_scene(1, 4);
    scene.nodes[0] = node(1, Kind::Column, None, &[("layout", 3)]);
    scene.reindex();
    for width in [301, 302, 301] {
        scene.nodes.swap(1, 3);
        scene.reindex();
        painter.structure_changed(&scene);
        let size = (width, 160);
        painter.prepare(&scene, size, 1.25);
        painter.assert_fresh(&scene, size, 1.25);
        let solver = &painter.nodes[&3].solver;
        assert_ne!(
            solver.unrounded_layout.size.width,
            solver.final_layout.size.width
        );
        assert_eq!(solver.final_layout.size.width.fract(), 0.);
    }
}

#[test]
fn large_growth_preserves_layout_without_rebuilding_survivors() {
    let mut grid = node(2, Kind::Column, Some(0), &[("layout", 3), ("height", 48)]);
    grid.attrs.extra_mut().direction = "rtl".into();
    let mut trigger = node(3, Kind::Column, Some(1), &[("span", 2), ("layout", 65)]);
    trigger.attrs.id = "trigger".into();
    let mut popup = node(7, Kind::Button, Some(0), &[("width", 20), ("height", 10)]);
    let mut budget =
        crate::app::budget::Budget::new(1, crate::app::budget::retained_bytes(&popup)).unwrap();
    popup
        .attrs
        .set(
            "anchor",
            "bottom,start,4,8,true,true,id:trigger",
            &mut budget,
        )
        .unwrap();
    let mut scene = Scene {
        nodes: vec![
            node(1, Kind::Column, None, &[("start", 0), ("cross", 4)]),
            grid,
            trigger,
            node(4, Kind::Column, Some(2), &[]),
            node(5, Kind::Column, Some(2), &[]),
            node(6, Kind::Column, Some(1), &[]),
            popup,
        ],
        ..Default::default()
    };
    let mut painter = Painter::default();
    sync_and_compare(&mut painter, &mut scene);
    let popup = painter.rect(7).unwrap();
    scene
        .nodes
        .extend((8..=1024).map(|id| node(id, Kind::Column, Some(0), &[("height", 12)])));
    let c = sync_and_compare(&mut painter, &mut scene);
    assert_eq!((c.sync_reused, c.sync_taffy_rebuilt), (7, 0));
    assert_eq!(painter.child_slots.len(), 1023);
    assert_eq!(painter.rect(7).unwrap(), popup);
    assert_eq!(painter.rect(4).unwrap(), painter.rect(5).unwrap());
    let span = painter.rect(3).unwrap();
    assert_eq!(span.width(), 200.);
    assert_eq!(span.x0, painter.rect(6).unwrap().x1);
    assert!(painter.nodes[&1].scroll_max.y > 0.);
    painter.prepare(&scene, (360, 180), 1.);
    painter.assert_fresh(&scene, (360, 180), 1.);
    assert_eq!(painter.nodes[&3].rect.width(), 240.);

    scene.nodes[6].style = node(7, Kind::Button, Some(0), &[("width", 500), ("height", 10)]).style;
    painter.invalidate(7);
    sync_and_compare(&mut painter, &mut scene);
    assert_eq!(painter.constrained, [7]);
    scene.nodes[6].parent = Some(1);
    sync_and_compare(&mut painter, &mut scene);
    assert_eq!(painter.constrained, [7]);
    painter.prepare(&scene, (600, 180), 1.);
    painter.assert_fresh(&scene, (600, 180), 1.);
    assert!(painter.constrained.is_empty());
    assert_eq!(painter.nodes[&7].rect.width(), 500.);
}

#[test]
fn same_size_disjoint_replacement_never_materializes_union() {
    let mut painter = Painter::default();
    sync_and_compare(&mut painter, &mut flat_scene(1, 10_000));
    assert!((10_000..=11_000).contains(&painter.child_slots.capacity()));
    let cap = painter.nodes.capacity();
    let c = sync_and_compare(&mut painter, &mut flat_scene(10_001, 10_000));
    assert_eq!((c.sync_reused, c.sync_peak_union), (0, 20_000));
    assert_eq!(c.sync_peak_live, 10_000);
    assert_eq!(painter.nodes.capacity(), cap);
}

#[test]
fn bulk_replacement_compacts_only_above_threshold() {
    for (removed, kept, bulk) in [
        (511, 1, false),
        (512, 1, true),
        (512, 128, false),
        (513, 128, true),
    ] {
        let mut painter = Painter::default();
        let len = removed + kept;
        let mut scene = flat_scene(1, len);
        sync_and_compare(&mut painter, &mut scene);
        for item in &mut scene.nodes[kept as usize..] {
            item.id += len;
        }
        let c = sync_and_compare(&mut painter, &mut scene);
        assert_eq!(c.sync_taffy_rebuilt, u64::from(bulk));
        assert_eq!(c.nodes_created, removed);
        assert_eq!(c.sync_taffy_len, len);
        assert_eq!(painter.child_slots.len(), len as usize - 1);
    }
}

#[test]
fn surviving_child_moves_out_of_removed_parent() {
    let mut painter = Painter::default();
    let mut scene = flat_scene(1, 3);
    scene.nodes[2].parent = Some(1);
    sync_and_compare(&mut painter, &mut scene);
    let child = painter.nodes.slot(&3);
    scene.nodes.remove(1);
    scene.nodes[1].parent = Some(0);
    let c = sync_and_compare(&mut painter, &mut scene);
    assert_ne!(painter.nodes.slot(&3), child);
    assert_eq!(painter.nodes[&3].parent, Some(1));
    assert_eq!((c.children_detached, c.children_attached), (1, 1));
}

#[test]
fn sibling_parent_swap_rebuilds_both_child_ranges() {
    let mut painter = Painter::default();
    let mut scene = flat_scene(1, 5);
    scene.nodes[2].parent = Some(1);
    scene.nodes[4].parent = Some(3);
    sync_and_compare(&mut painter, &mut scene);
    scene.nodes.swap(2, 4);
    scene.nodes[2].parent = Some(1);
    scene.nodes[4].parent = Some(3);
    let c = sync_and_compare(&mut painter, &mut scene);
    assert_eq!((c.children_detached, c.children_attached), (2, 2));
    for (parent, child) in [(2, 5), (4, 3)] {
        let start = painter.nodes[&parent].child_start as usize;
        assert_eq!(Some(painter.child_slots[start]), painter.nodes.slot(&child));
        assert_eq!(painter.nodes[&child].parent, Some(parent));
    }
}

#[test]
fn removing_last_child_invalidates_layout() {
    let mut painter = Painter::default();
    let mut scene = flat_scene(1, 3);
    scene.nodes[1] = node(2, Kind::Column, Some(0), &[]);
    scene.nodes[2].parent = Some(1);
    sync_and_compare(&mut painter, &mut scene);
    let height = painter.nodes[&2].rect.height();
    scene.nodes.pop();
    let c = sync_and_compare(&mut painter, &mut scene);
    assert_eq!((c.children_detached, c.children_attached), (1, 0));
    assert_eq!(c.taffy_solves, 1);
    assert!(painter.nodes[&2].rect.height() < height);
}

#[test]
fn repeated_hide_restore_reuses_capacity() {
    let mut painter = Painter::default();
    let mut full = flat_scene(1, 1_001);
    let mut hidden = flat_scene(1, 1);
    sync_and_compare(&mut painter, &mut full);
    let cap = painter.nodes.capacity();
    let edge_cap = painter.child_slots.capacity();
    for _ in 0..4 {
        for scene in [&mut hidden, &mut full] {
            let c = sync_and_compare(&mut painter, scene);
            assert_eq!(c.sync_peak_live, 1_001);
            assert!(painter.child_slots.capacity() <= edge_cap);
            assert!(painter.next_child_slots.capacity() <= edge_cap);
            assert_eq!(c.sync_taffy_rebuilt, u64::from(scene.nodes.len() == 1));
            assert_eq!(painter.nodes.capacity(), cap);
        }
    }
}

#[test]
fn style_write_covers_intrinsic_invalidation_and_label_transitions() {
    let mut scene = flat_scene(1, 2);
    let mut painter = Painter::default();
    sync_and_compare(&mut painter, &mut scene);
    let profile = crate::app::FrameProfile::enabled();
    painter.set_profile(profile.clone());
    for (kind, width, text, writes, marks) in [
        (Kind::Text, 120, "", 1, 0),
        (Kind::Text, 48, "one two three\nfour", 1, 0),
        (Kind::Text, 48, "short", 0, 1),
        (Kind::Column, 48, "", 0, 1),
        (Kind::Column, 48, "", 0, 0),
        (Kind::Input, 96, "", 1, 0),
    ] {
        let mut child = node(2, kind, Some(0), &[("width", width)]);
        child.text = text.into();
        if kind == Kind::Input {
            child.placeholder = "hint".into();
        }
        scene.nodes[1] = child;
        painter.invalidate(2);
        painter.prepare(&scene, (300, 160), 1.);
        painter.assert_fresh(&scene, (300, 160), 1.);
        let c = profile.take();
        assert_eq!((c.styles_written, c.explicit_dirty_marks), (writes, marks));
    }
    assert!(painter.nodes[&2].label.realized().unwrap().placeholder);
}

fn input_scene() -> Scene {
    let mut input = node(
        4,
        Kind::Input,
        Some(2),
        &[("width", 117), ("height", 35), ("overflow", 1)],
    );
    input.placeholder = "Search customers".into();
    let mut scene = Scene {
        nodes: vec![
            node(1, Kind::Column, None, &[]),
            node(2, Kind::Column, Some(0), &[("width", 298), ("height", 95)]),
            node(3, Kind::Row, Some(1), &[("width", 241), ("height", 62)]),
            input,
            node(5, Kind::Button, Some(2), &[("width", 37), ("height", 25)]),
            node(6, Kind::Text, Some(0), &[]),
        ],
        ..Default::default()
    };
    scene.reindex();
    scene
}

#[test]
fn isolated_input_rounds_only_its_path_and_keeps_editor_geometry() {
    for scale in [1., 1.25, 1.5, 2.] {
        let mut scene = input_scene();
        let mut painter = Painter::default();
        let size = (803, 451);
        painter.set_focus(Some(4));
        painter.prepare(&scene, size, scale);
        let profile = crate::app::FrameProfile::enabled();
        painter.set_profile(profile.clone());
        for text in [
            "x",
            "long enough to scroll the caret past the clipped right edge",
            "ab",
            "",
            "xyz",
        ] {
            let old = painter.nodes[&4]
                .solver
                .final_layout
                .scrollable_overflow_rect;
            scene.nodes[3].text = text.into();
            painter.invalidate(4);
            painter.set_selection(4, text.len().saturating_sub(1), text.len());
            if text == "xyz" {
                painter.set_preedit(4, "事".into(), Some(3));
            }
            painter.prepare(&scene, size, scale);
            let c = profile.take();
            assert_eq!(
                (c.taffy_solves, c.rounded_nodes, c.geometry_visits),
                (1, 4, 0)
            );
            assert_eq!(c.changed_layouts, 1);
            assert_ne!(
                old,
                painter.nodes[&4]
                    .solver
                    .final_layout
                    .scrollable_overflow_rect
            );
            painter.assert_fresh(&scene, size, scale);
        }
    }
}

#[test]
fn rtl_input_refits_when_both_values_fit_the_same_overflow_rect() {
    let mut scene = input_scene();
    scene.nodes[3].attrs.extra_mut().direction = "rtl".into();
    scene.nodes[3].text = "a".into();
    let mut painter = Painter::default();
    painter.prepare(&scene, (803, 451), 1.25);
    let profile = crate::app::FrameProfile::enabled();
    painter.set_profile(profile.clone());
    scene.nodes[3].text = "abcd".into();
    painter.invalidate(4);
    painter.prepare(&scene, (803, 451), 1.25);
    let c = profile.take();
    assert_eq!(
        (
            c.taffy_solves,
            c.changed_layouts,
            c.rounded_nodes,
            c.geometry_visits
        ),
        (1, 0, 4, 0)
    );
    painter.assert_fresh(&scene, (803, 451), 1.25);
}

#[test]
fn editing_single_line_input_keeps_ancestor_scroll_range_stable() {
    let mut scene = input_scene();
    scene.nodes[2] = node(
        3,
        Kind::Row,
        Some(1),
        &[("width", 241), ("height", 62), ("overflow", 2)],
    );
    scene.nodes[3] = node(4, Kind::Input, Some(2), &[("width", 117), ("height", 35)]);
    scene.reindex();
    let mut painter = Painter::default();
    let size = (803, 451);
    painter.prepare(&scene, size, 1.);
    scene.nodes[3].text = "a long search query that overflows the parent".repeat(2);
    painter.invalidate(4);
    painter.prepare(&scene, size, 1.);
    assert_eq!(painter.nodes[&3].scroll_max.x, 0.);
    painter.assert_fresh(&scene, size, 1.);
}

#[test]
fn input_edits_requiring_full_geometry() {
    for case in [
        "wrap",
        "multiline",
        "scroll",
        "reflow",
        "style",
        "resize",
        "absolute",
        "anchor",
        "two edits",
    ] {
        let mut scene = input_scene();
        match case {
            "wrap" | "multiline" => {
                scene.nodes[3] = node(
                    4,
                    Kind::Input,
                    Some(2),
                    &[
                        ("width", 117),
                        ("height", 35),
                        ("text_wrap", i64::from(case == "wrap")),
                    ],
                );
                scene.nodes[3].attrs.extra_mut().mode = "multiline".into();
            }
            "scroll" => {
                scene.nodes[3] = node(
                    4,
                    Kind::Input,
                    Some(2),
                    &[("width", 117), ("height", 35), ("overflow", 2)],
                )
            }
            "reflow" => scene.nodes[3] = node(4, Kind::Input, Some(2), &[]),
            "absolute" => {
                scene.nodes[1] = node(
                    2,
                    Kind::Column,
                    Some(0),
                    &[("position", 1), ("width", 298), ("height", 95)],
                )
            }
            "anchor" => {
                use crate::app::budget::{Budget, retained_bytes};
                scene.nodes[3].attrs.id = "search".into();
                let popup = &mut scene.nodes[5];
                let mut budget = Budget::new(1, retained_bytes(popup)).unwrap();
                popup
                    .attrs
                    .set(
                        "anchor",
                        "bottom,start,4,8,true,true,id:search",
                        &mut budget,
                    )
                    .unwrap();
            }
            _ => {}
        }
        scene.reindex();
        let mut painter = Painter::default();
        painter.prepare(&scene, (803, 451), 1.);
        let sibling = painter.rect(5);
        let profile = crate::app::FrameProfile::enabled();
        painter.set_profile(profile.clone());
        if case == "style" {
            scene.nodes[4].style = node(5, Kind::Button, Some(2), &[("width", 51)]).style;
            painter.mark_changed(5, false);
        }
        if case == "two edits" {
            scene.nodes[5].text = "second change".into();
            painter.invalidate(6);
        }
        scene.nodes[3].text = "a long search query that overflows the parent".repeat(2);
        painter.invalidate(4);
        let size = if case == "resize" {
            (805, 453)
        } else {
            (803, 451)
        };
        painter.prepare(&scene, size, 1.);
        let c = profile.take();
        let n = scene.nodes.len() as u64;
        assert_eq!(c.rounded_nodes, n * c.taffy_solves, "{case}");
        assert_eq!(c.geometry_visits, n, "{case}");
        if case == "reflow" {
            assert_ne!(sibling, painter.rect(5));
        }
        painter.assert_fresh(&scene, size, 1.);
    }
}

#[test]
fn structural_noop_does_not_rewrite_children_or_styles() {
    let mut painter = Painter::default();
    let mut scene = flat_scene(1, 10);
    sync_and_compare(&mut painter, &mut scene);
    let c = sync_and_compare(&mut painter, &mut scene);
    assert_eq!((c.children_detached, c.children_attached), (0, 0));
    assert_eq!((c.styles_written, c.explicit_dirty_marks), (0, 0));
    assert_eq!(c.taffy_solves, 0);
}

impl Painter {
    fn rect(&self, id: NodeId) -> Option<Rect> {
        let item = self.nodes.get(&id)?;
        Some(self.world_transform(item).transform_rect_bbox(item.rect))
    }
}

fn pixels(painter: &mut Painter, scene: &Scene) -> Vec<u8> {
    use anyrender::ImageRenderer;
    use anyrender_vello_cpu::VelloCpuImageRenderer;
    let mut renderer = VelloCpuImageRenderer::new(160, 160);
    let mut pixels = Vec::new();
    renderer.render_to_vec(
        |target| painter.paint(scene, target, (160, 160), 1., None, None, None),
        &mut pixels,
    );
    pixels
}

#[test]
fn siblings_share_the_same_resolved_style() {
    let mut scene = Scene {
        nodes: vec![
            node(1, Kind::Column, None, &[]),
            node(2, Kind::Text, Some(0), &[("text_size", 21)]),
            node(3, Kind::Text, Some(0), &[("text_size", 21)]),
        ],
        ..Default::default()
    };
    scene.reindex();
    let mut painter = Painter::default();
    painter.prepare(&scene, (300, 160), 1.);
    assert_eq!(painter.nodes[&2].style.text.size, 21.);
    assert!(Rc::ptr_eq(&painter.nodes[&2].flex, &painter.nodes[&3].flex));
    assert!(Rc::ptr_eq(
        &painter.nodes[&2].style,
        &painter.nodes[&3].style
    ));
}

#[test]
fn profile_separates_cached_rebuild_and_refit_from_solver_and_teardown() {
    use crate::app::{FrameProfile, Stage::*};

    let mut label = node(2, Kind::Text, Some(0), &[("text_wrap", 0)]);
    label.text = "Cached caption".into();
    let mut scene = Scene {
        nodes: vec![node(1, Kind::Column, None, &[]), label],
        ..Default::default()
    };
    scene.reindex();
    let mut painter = Painter::default();
    let profile = FrameProfile::enabled();
    painter.set_profile(profile.clone());
    painter.prepare(&scene, (300, 160), 1.);
    let initial = profile.take();
    assert_eq!(initial.nodes_created, 2);
    assert_eq!(initial.text_measured, 0);

    // A content invalidation with identical metrics needs no solver pass.
    painter.mark_changed(2, true);
    painter.prepare(&scene, (300, 160), 1.);
    let rebuild = profile.take();
    assert_eq!((rebuild.text_cache_hits, rebuild.text_shaped), (1, 0));
    assert_eq!(rebuild.text_fitted, 1);
    let empty = crate::app::profile::StageCounters::default();
    assert!(!rebuild.elapsed_since(&empty, TextBuild).is_zero());
    assert!(rebuild.elapsed_since(&empty, Taffy).is_zero());

    scene.nodes.pop();
    scene.reindex();
    painter.structure_changed(&scene);
    painter.prepare(&scene, (300, 160), 1.);
    let teardown = profile.take();
    assert_eq!((teardown.nodes_created, teardown.nodes_removed), (0, 1));
    assert!(!teardown.elapsed_since(&empty, TreeTeardown).is_zero());
}

#[test]
fn bulk_teardown_preserves_surviving_content_focus_and_scroll() {
    let mut scene = Scene {
        nodes: vec![
            node(1, Kind::Row, None, &[("start", 0), ("overflow", 1)]),
            node(
                2,
                Kind::Column,
                Some(0),
                &[("start", 0), ("width", 80), ("height", 48), ("overflow", 2)],
            ),
        ],
        ..Default::default()
    };
    for id in 3..=5 {
        let mut button = node(id, Kind::Button, Some(1), &[("width", 80), ("height", 24)]);
        button.text = "Keep".into();
        scene.nodes.push(button);
    }
    scene
        .nodes
        .extend((6..606).map(|id| node(id, Kind::Column, Some(0), &[])));
    scene.reindex();
    let size = (160, 48);
    let mut painter = Painter::default();
    let profile = crate::app::FrameProfile::enabled();
    painter.set_profile(profile.clone());
    painter.set_focus(Some(4));
    painter.prepare(&scene, size, 1.);
    assert!(painter.access_scroll_by(2, Vec2::new(0., 12.)));
    let scroll = painter.nodes[&2].scroll;
    let label = |p: &Painter| std::ptr::from_ref(p.nodes[&4].label.realized().unwrap());
    let before = label(&painter);
    let rect = painter.rect(4);
    let style = painter.nodes[&4].style.clone();
    profile.take();

    scene.nodes.truncate(5);
    scene.reindex();
    painter.structure_changed(&scene);
    painter.prepare(&scene, size, 1.);
    let counts = profile.take();
    assert_eq!(counts.nodes_removed, 600);
    assert_eq!((counts.sync_taffy_rebuilt, counts.sync_taffy_len), (1, 5));
    assert_eq!((counts.text_shaped, counts.text_cache_hits), (0, 0));
    assert_eq!(label(&painter), before);
    assert_eq!(painter.nodes[&2].scroll, scroll);
    assert_eq!(painter.interaction.focused, Some(4));
    assert_eq!(painter.nodes[&4].style, style);
    assert_eq!(painter.rect(4), rect);

    let hidden = scene.nodes.len();
    for count in [600, 599, 0, 600] {
        scene.nodes[2..hidden].reverse();
        scene.nodes.truncate(hidden);
        scene
            .nodes
            .extend((6..6 + count).map(|id| node(id, Kind::Column, Some(0), &[])));
        scene.reindex();
        painter.structure_changed(&scene);
        painter.prepare(&scene, size, 1.);

        let mut fresh = Painter::default();
        fresh.set_focus(Some(4));
        fresh.prepare(&scene, size, 1.);
        assert!(fresh.access_scroll_by(2, scroll));
        assert_eq!(painter.interaction.focused, fresh.interaction.focused);
        assert_eq!(painter.nodes[&2].scroll, fresh.nodes[&2].scroll);
        assert_eq!(painter.visible_ids(), fresh.visible_ids());
        for y in [6., 24., 42.] {
            assert_eq!(painter.hit(20., y), fresh.hit(20., y));
        }
        assert_eq!(painter.hit(20., 24.), Some(4));
    }
    // A fresh painter starts at the origin.
    assert!(painter.access_scroll_by(2, -scroll));
    painter.assert_fresh(&scene, size, 1.);
}

#[test]
fn pass_styles_match_uncached_across_inheritance_states_and_viewports() {
    let base = StyleRule::default();
    let mut root = node(1, Kind::Column, None, &[("theme", 0)]);
    root.attrs.extra_mut().locale = "en".into();
    let mut scene = Scene {
        nodes: vec![root],
        ..Default::default()
    };
    let mut child = glui_bytecode::Style::default();
    child.color_token(base, "background", "accent").unwrap();
    child.color_token(base, "text_color", "muted").unwrap();
    child
        .property(base.and("hover", 0).unwrap(), "width", [53, 0, 0, 0])
        .unwrap();
    child
        .property(base.and("selected", 0).unwrap(), "overflow", [2, 0, 0, 0])
        .unwrap();
    child
        .property(base.and("min_width", 240).unwrap(), "height", [32, 0, 0, 0])
        .unwrap();
    for i in 0..3 {
        let parent = scene.nodes.len();
        let mut group = node(parent as u64 + 1, Kind::Column, Some(0), &[]);
        let mut style = glui_bytecode::Style::default();
        style.property(base, "overflow", [i, 0, 0, 0]).unwrap();
        style
            .property(base, "text_size", [14 + i, 0, 0, 0])
            .unwrap();
        style.token(base, "accent", 0x345678 + i).unwrap();
        group.style = style.into();
        if i == 2 {
            group.attrs.extra_mut().direction = "rtl".into();
            group.attrs.extra_mut().contrast = "high".into();
        }
        scene.nodes.push(group);
        for kind in [
            Kind::Input,
            Kind::Button,
            Kind::Text,
            Kind::Row,
            Kind::Column,
        ] {
            for selected in [false, true, false, true] {
                let mut n = node(scene.nodes.len() as u64 + 1, kind, Some(parent), &[]);
                n.style = (&child).into();
                n.attrs.selected = selected;
                scene.nodes.push(n);
            }
        }
    }
    scene.reindex();
    let mut cached = Painter::default();
    let mut direct = Painter::default();
    direct.styles.disabled = true;
    for (width, scale, dark, hover) in [
        (320, 1., false, Some(7)),
        (200, 1., false, Some(9)),
        (480, 2., true, Some(7)),
        (480, 2., false, None),
    ] {
        for p in [&mut cached, &mut direct] {
            p.set_system_dark(dark);
            p.set_hover(hover);
            p.prepare(&scene, (width, 400), scale);
        }
        assert_eq!(cached.responsive, direct.responsive);
        for n in &scene.nodes {
            let a = &cached.nodes[&n.id];
            let b = &direct.nodes[&n.id];
            assert_eq!(a.style, b.style, "style of {}", n.id);
            assert_eq!(a.flex, b.flex, "flex of {}", n.id);
        }
    }
}

#[test]
fn visual_changes_repaint_cached_text_without_layout() {
    let mut label = node(2, Kind::Text, Some(0), &[]);
    label.text = "MMMM".into();
    let mut scene = Scene {
        nodes: vec![node(1, Kind::Column, None, &[]), label],
        ..Default::default()
    };
    scene.reindex();
    let mut painter = Painter::default();
    let mut raw = glui_bytecode::Style::default();
    raw.property(Default::default(), "border", [4, 0, 0, 0])
        .unwrap();
    scene.nodes[1].style = (&raw).into();
    let mut before = pixels(&mut painter, &scene);
    let runs = painter.layout_runs;
    for (field, args) in [
        ("background", [0xffeeee, 0, 0, 0]),
        ("border", [-2, 0x00ff00, 0, 0]),
        ("text_color", [0x0000ff, 0, 0, 0]),
        ("opacity", [50, 0, 0, 0]),
    ] {
        raw.property(Default::default(), field, args).unwrap();
        scene.nodes[1].style = (&raw).into();
        painter.mark_changed(2, false);
        let after = pixels(&mut painter, &scene);
        assert_eq!(painter.layout_runs, runs, "{field}");
        assert!(before != after, "{field}");
        assert!(after == pixels(&mut Painter::default(), &scene), "{field}");
        before = after;
    }
}

#[test]
fn inherited_ink_and_wrapping_span_brush_changes_repaint_without_layout() {
    for rich in [false, true] {
        let mut label = node(2, Kind::Text, Some(0), &[("width", 92), ("text_size", 24)]);
        label.text = "MMM MMM MMM".into();
        if rich {
            label.attrs.extra_mut().spans = "v1;11,b,@accent".into();
        }
        let mut scene = Scene {
            nodes: vec![node(1, Kind::Column, None, &[]), label],
            ..Default::default()
        };
        scene.reindex();
        let mut painter = Painter::default();
        let mut root = glui_bytecode::Style::default();
        if !rich {
            root.color_token(Default::default(), "text_color", "accent")
                .unwrap();
        }
        for (theme, rgb) in [(1, [0x23, 0x5f, 0x50]), (2, [0x83, 0xd5, 0xc2])] {
            root.property(Default::default(), "theme", [theme, 0, 0, 0])
                .unwrap();
            scene.nodes[0].style = (&root).into();
            painter.mark_changed(1, false);
            let rendered = pixels(&mut painter, &scene);
            assert_eq!(painter.layout_runs, 1);
            assert!(painter.nodes[&2].label.realized().unwrap().visible().len() > 1);
            assert!(rendered.chunks_exact(4).any(|p| p[..3] == rgb));
            assert!(rendered == pixels(&mut Painter::default(), &scene));
        }
        if rich {
            for (spans, runs) in [("v1;11,b,@danger", 1), ("v1;11,i,@danger", 2)] {
                scene.nodes[1].attrs.extra_mut().spans = spans.into();
                painter.mark_changed(2, false);
                let rendered = pixels(&mut painter, &scene);
                assert_eq!(painter.layout_runs, runs);
                assert!(rendered == pixels(&mut Painter::default(), &scene));
            }
        }
    }
}

#[test]
fn transform_changes_move_hits_without_layout() {
    let mut scene = Scene {
        nodes: vec![
            node(1, Kind::Column, None, &[]),
            node(2, Kind::Button, Some(0), &[("width", 40), ("height", 20)]),
        ],
        ..Default::default()
    };
    scene.reindex();
    let mut painter = Painter::default();
    painter.prepare(&scene, (160, 160), 1.);
    let center = painter.rect(2).unwrap().center();
    for (name, value, dx, width, height) in [
        ("translate", 36, 36., 40., 20.),
        ("translate_inline", 14, 14., 40., 20.),
        ("translate_percent", 50, 20., 40., 20.),
        ("translate_inline_percent", -25, -10., 40., 20.),
        ("rotate", 90, 0., 20., 40.),
        ("scale", 150, 0., 60., 30.),
    ] {
        scene.nodes[1].style = node(
            2,
            Kind::Button,
            Some(0),
            &[("width", 40), ("height", 20), (name, value)],
        )
        .style;
        painter.mark_changed(2, false);
        painter.prepare(&scene, (160, 160), 1.);
        assert_eq!(painter.layout_runs, 1, "{name}");
        let rect = painter.rect(2).unwrap();
        assert!((rect.width() - width).abs() < 0.001);
        assert!((rect.height() - height).abs() < 0.001);
        assert_eq!(rect.center().x, center.x + dx);
        assert_eq!(painter.hit(rect.x1 - 1., center.y), Some(2));
        assert_ne!(painter.hit(rect.x1 + 1., center.y), Some(2));
    }
    scene.nodes[1].style = node(
        2,
        Kind::Button,
        Some(0),
        &[("width", 40), ("height", 20), ("scale", 0)],
    )
    .style;
    painter.mark_changed(2, false);
    painter.prepare(&scene, (160, 160), 1.);
    assert_ne!(painter.hit(center.x, center.y), Some(2));
    assert_eq!(painter.local_position(2, center.x, center.y), None);
}

#[test]
fn layout_properties_each_reflow_once() {
    let mut label = node(3, Kind::Text, Some(1), &[("width", 90)]);
    label.text = "long wrapping caption".into();
    let mut scene = Scene {
        nodes: vec![
            node(1, Kind::Column, None, &[]),
            node(2, Kind::Column, Some(0), &[("start", 0)]),
            label,
            node(4, Kind::Column, Some(1), &[("height", 10)]),
        ],
        ..Default::default()
    };
    scene.reindex();
    let mut painter = Painter::default();
    let size = (400, 400);
    painter.prepare(&scene, size, 1.);
    let mut container = glui_bytecode::Style::default();
    container
        .property(Default::default(), "start", [0; 4])
        .unwrap();
    let mut text = glui_bytecode::Style::default();
    text.property(Default::default(), "width", [90, 0, 0, 0])
        .unwrap();
    for (id, name, value) in [
        (2, "width", 160),
        (2, "height", 300),
        (2, "padding", 6),
        (2, "gap", 8),
        (2, "border", 3),
        (3, "text_size", 24),
        (3, "text_wrap", 0),
    ] {
        let runs = painter.layout_runs;
        let before = [2, 3, 4].map(|id| painter.rect(id));
        let raw = if id == 2 { &mut container } else { &mut text };
        raw.property(Default::default(), name, [value, 0, 0, 0])
            .unwrap();
        scene.nodes[id as usize - 1].style = (&*raw).into();
        painter.mark_changed(id, false);
        painter.prepare(&scene, size, 1.);
        assert_eq!(painter.layout_runs, runs + 1, "{name}");
        assert_ne!(before, [2, 3, 4].map(|id| painter.rect(id)), "{name}");
        painter.assert_fresh(&scene, size, 1.);
    }
}

#[test]
fn press_feedback_only_tints_controls_without_an_active_style() {
    use anyrender::ImageRenderer;
    use anyrender_vello_cpu::VelloCpuImageRenderer;

    let mut renderer = VelloCpuImageRenderer::new(40, 40);
    let mut press = |mut target: Node, authored: bool| {
        let mut style = glui_bytecode::Style::default();
        let base = StyleRule::default();
        style
            .property(base, "background", [0xffffff, 0, 0, 0])
            .unwrap();
        if authored {
            style
                .property(
                    base.and("active", 0).unwrap(),
                    "background",
                    [0xff0000, 0, 0, 0],
                )
                .unwrap();
        }
        if target.attrs.selected {
            style
                .property(
                    base.and("selected", 0).unwrap(),
                    "background",
                    [0x00ff00, 0, 0, 0],
                )
                .unwrap();
        }
        target.style = style.into();
        let mut scene = Scene {
            nodes: vec![target],
            ..Scene::default()
        };
        scene.reindex();
        let mut painter = Painter::default();
        painter.prepare(&scene, (40, 40), 1.);
        let hit = painter.hit_node(20., 20.);
        let active = painter.set_pressed(&scene, hit);
        let mut pixels = Vec::new();
        renderer.reset();
        renderer.render_to_vec(
            |target| painter.paint(&scene, target, (40, 40), 1., hit, None, active),
            &mut pixels,
        );
        let center = 4 * (20 * 40 + 20);
        (
            painter.interaction.active,
            [pixels[center], pixels[center + 1], pixels[center + 2]],
        )
    };
    let idle = (None, [255; 3]);
    for kind in [Kind::Column, Kind::Row, Kind::Text] {
        assert_eq!(press(node(1, kind, None, &[]), false), idle);
    }
    for name in ["wheel", "key_down", "click", "pointer_down"] {
        let mut container = node(1, Kind::Column, None, &[]);
        container.attrs.handlers.push(crate::app::events::Handler {
            name: name.into(),
            capture: false,
            callback: Value::Int(0),
        });
        assert_eq!(press(container, false), idle);
    }
    for role in ["checkbox", "radio", "switch", "link", "slider"] {
        let mut control = node(1, Kind::Button, None, &[]);
        control.attrs.extra_mut().role = role.into();
        assert_eq!(press(control, false), idle, "{role}");
    }
    let mut selected = node(1, Kind::Button, None, &[]);
    selected.attrs.selected = true;
    assert_eq!(press(selected, true), (Some(1), [0, 255, 0]));
    let mut input = node(1, Kind::Input, None, &[]);
    input.click = Some(Value::Int(0)); // Submit isn't a pointer activation.
    assert_eq!(press(input, false), idle);
    let mut disabled = node(1, Kind::Button, None, &[]);
    disabled.attrs.disabled = true;
    assert_eq!(press(disabled, true), idle);
    let (active, rgb) = press(node(1, Kind::Button, None, &[]), false);
    assert_eq!(active, Some(1));
    assert!(rgb.iter().all(|v| (223..=225).contains(v)), "{rgb:?}");
    for kind in [Kind::Button, Kind::Column] {
        assert_eq!(
            press(node(1, kind, None, &[]), true),
            (Some(1), [255, 0, 0])
        );
    }
}

#[test]
fn fractional_scale_bordered_scroll_dialog_has_no_phantom_scrollbar() {
    let mut scene = Scene {
        nodes: vec![
            node(1, Kind::Column, None, &[]),
            node(
                2,
                Kind::Column,
                Some(0),
                &[
                    ("width", 322),
                    ("height", 162),
                    ("border", 1),
                    ("overflow", 2),
                ],
            ),
            node(3, Kind::Column, Some(1), &[("width", 320), ("height", 160)]),
        ],
        ..Default::default()
    };
    scene.reindex();
    let mut painter = Painter::default();
    let mut list = PaintList::default();
    for scale in [1., 1.25, 1.5, 1.75] {
        // At 1.25x the 402.5px panel starts at x = 400.25 in a 1203px viewport.
        for size in [(1202, 602), (1203, 603)] {
            painter.paint_list(&scene, &mut list, size, scale, None, None, None);
            let panel = &painter.nodes[&2];
            assert_eq!(panel.scroll_max, Vec2::ZERO, "{size:?} at {scale}x");
            let painted = list.census();
            assert_eq!(painted.rects + painted.rounded, 0, "{size:?} at {scale}x");
        }
    }
}

#[test]
fn single_line_input_and_truncated_text_do_not_trigger_ancestor_horizontal_scroll() {
    let mut scene = Scene {
        nodes: vec![
            node(1, Kind::Column, None, &[]),
            node(
                2,
                Kind::Column,
                Some(0),
                &[("width", 160), ("height", 96), ("overflow", 2)],
            ),
            node(3, Kind::Input, Some(1), &[("width", 160), ("height", 36)]),
            node(
                4,
                Kind::Text,
                Some(1),
                &[("width", 160), ("height", 36), ("text_wrap", 2)],
            ),
        ],
        ..Default::default()
    };
    for leaf in &mut scene.nodes[2..] {
        leaf.text = "A very long line that cannot fit inside the panel".repeat(4);
    }
    scene.reindex();
    let mut painter = Painter::default();
    painter.prepare(&scene, (320, 200), 1.);
    assert_eq!(painter.nodes[&2].scroll_max.x, 0.);
}

#[test]
fn one_pixel_overflow_paints_scrollbars_on_both_axes() {
    let mut scene = Scene {
        nodes: vec![
            node(1, Kind::Column, None, &[("overflow", 2)]),
            node(2, Kind::Column, Some(0), &[("width", 101), ("height", 81)]),
        ],
        ..Default::default()
    };
    scene.reindex();
    let mut painter = Painter::default();
    let list = parity(&mut painter, &scene, (100, 80), 1., None, None);
    assert_eq!(painter.nodes[&1].scroll_max, Vec2::new(1., 1.));
    let painted = list.census();
    assert_eq!(painted.rects + painted.rounded, 2);
}

#[test]
fn overlay_thumbs_paint_after_children_and_do_not_intercept_hits() {
    use anyrender::ImageRenderer;
    use anyrender_vello_cpu::VelloCpuImageRenderer;
    let mut scene = Scene {
        nodes: vec![
            node(
                1,
                Kind::Column,
                None,
                &[("start", 0), ("cross", 1), ("overflow", 2)],
            ),
            node(
                2,
                Kind::Button,
                Some(0),
                &[("width", 160), ("height", 160), ("background", 0xffffff)],
            ),
        ],
        ..Scene::default()
    };
    scene.reindex();
    let mut painter = Painter::default();
    let mut renderer = VelloCpuImageRenderer::new(80, 80);
    let mut render = |hover| {
        let mut pixels = Vec::new();
        renderer.reset();
        renderer.render_to_vec(
            |target| painter.paint(&scene, target, (80, 80), 1., hover, None, None),
            &mut pixels,
        );
        let sample = |x, y| pixels[4usize * (80usize * y + x)];
        [sample(75usize, 15usize), sample(15, 75), sample(75, 60)]
    };
    let idle = render(None);
    let hover = render(Some(2));
    assert!(hover[0] < idle[0] && idle[0] < 255);
    assert!(hover[1] < idle[1] && idle[1] < 255);
    assert_eq!(hover[2], 255);
    assert_eq!(painter.hit(75., 15.), Some(2));
    let hit = painter.hit_scrollbar(&scene, 70., 15.).unwrap();
    assert!(hit.vertical && hit.on_thumb);
    let track = painter.hit_scrollbar(&scene, 60., 75.).unwrap();
    assert!(!track.vertical && !track.on_thumb);
    painter.drag_scrollbar(track, 60., 75.);
    assert_eq!(painter.nodes[&1].scroll, Vec2::new(80., 0.));
    assert!(painter.hit_scrollbar(&scene, 81., 15.).is_none());
}

#[test]
fn scrollbar_respects_sibling_occlusion_and_modal_scope() {
    let mut scene = Scene {
        nodes: vec![
            node(1, Kind::Column, None, &[("layout", 65)]),
            node(
                2,
                Kind::Column,
                Some(0),
                &[("overflow", 2), ("start", 0), ("height", 80), ("width", 80)],
            ),
            node(3, Kind::Button, Some(1), &[("width", 80), ("height", 200)]),
            node(
                4,
                Kind::Button,
                Some(0),
                &[
                    ("position", 1),
                    ("top", 0),
                    ("right", 0),
                    ("width", 40),
                    ("height", 30),
                ],
            ),
        ],
        ..Scene::default()
    };
    scene.reindex();
    let mut painter = Painter::default();
    painter.prepare(&scene, (80, 80), 1.);
    assert_eq!(painter.nodes[&2].scroll_max.y, 120.);
    assert_eq!(painter.hit_node(75., 60.), Some(3));
    assert_eq!(painter.hit_node(75., 15.), Some(4));
    assert!(painter.hit_scrollbar(&scene, 75., 15.).is_none());
    assert_eq!(painter.hit_scrollbar(&scene, 75., 60.).unwrap().node, 2);
    scene.modal = Some(3);
    assert!(painter.hit_scrollbar(&scene, 75., 60.).is_none());
}

#[test]
fn shadows_and_rings_cull_by_ink_not_pointer_geometry() {
    let mut raw = glui_bytecode::Style::default();
    let base = StyleRule::default();
    for (name, n) in [
        ("width", 20),
        ("height", 20),
        ("position", 1),
        ("left", 120),
        ("top", 10),
    ] {
        raw.property(base, name, [n, 0, 0, 0]).unwrap();
    }
    raw.shadow_layer(
        base,
        glui_bytecode::Utility::InsetShadow,
        [-100, 0, 50, 10],
        255,
    )
    .unwrap();
    raw.shadow_layer(base, glui_bytecode::Utility::Outset, [-2, 0, 3, -2], 255)
        .unwrap();
    let focus = base.and("focus", 0).unwrap();
    raw.property(focus, "ring", [3, 18, 255, 0]).unwrap();
    raw.shadow_layer(
        base.and("active", 0).unwrap(),
        glui_bytecode::Utility::Outset,
        [-19, 0, 3, 2],
        255,
    )
    .unwrap();
    let mut child = node(2, Kind::Button, Some(0), &[]);
    child.style = raw.into();
    let mut scene = Scene {
        nodes: vec![node(1, Kind::Column, None, &[("overflow", 1)]), child],
        ..Scene::default()
    };
    scene.reindex();
    let mut painter = Painter::default();
    painter.prepare(&scene, (100, 60), 1.);
    assert_eq!(
        painter.nodes[&2].paint_bounds.get(),
        Rect::new(-10., -8., 26., 28.)
    );
    assert!(!painter.visible_ids().contains(&2));
    painter.set_focus(Some(2));
    painter.prepare(&scene, (100, 60), 1.);
    assert!(painter.visible_ids().contains(&2));
    assert_eq!(painter.nodes[&2].paint_bounds.get().x0, -22.);
    assert_eq!(painter.hit(99., 20.), None);
    painter.set_focus(None);
    painter.set_pressed(&scene, Some(2));
    painter.prepare(&scene, (100, 60), 1.);
    assert_eq!(painter.nodes[&2].paint_bounds.get().x0, -27.);
    assert_eq!(painter.layout_runs, 1);
    assert!(painter.visible_ids().contains(&2));
}

#[test]
fn main_axis_start_does_not_collapse_stretched_cards_or_clip_natural_text() {
    let mut label = node(5, Kind::Text, Some(0), &[("text_size", 15)]);
    label.text = "4 行 · 43 个字符".into();
    let mut scene = Scene {
        nodes: vec![
            node(1, Kind::Column, None, &[("cross", 4), ("start", 0)]),
            node(
                2,
                Kind::Column,
                Some(0),
                &[("layout", 2), ("cross", 4), ("start", 0)],
            ),
            node(3, Kind::Column, Some(1), &[]),
            node(4, Kind::Column, Some(1), &[]),
            label,
        ],
        ..Scene::default()
    };
    scene.reindex();
    let mut painter = Painter::default();
    painter.prepare(&scene, (800, 400), 1.0);
    assert_eq!(painter.rect(3).unwrap().width(), 400.0);
    assert_eq!(painter.rect(4).unwrap().x1, 800.0);
    scene.nodes[0].style = glui_bytecode::Style::default().into();
    painter.invalidate(1);
    painter.prepare(&scene, (800, 400), 1.0);
    let text = painter.nodes[&5].label.realized().unwrap().visible();
    assert_eq!(text.len(), 1);
    assert!(f64::from(text.height().floor()) <= painter.rect(5).unwrap().height());
}

#[test]
fn nested_scroll_moves_only_its_pane_and_clamps_after_unmount() {
    let button = |id, parent| {
        node(
            id,
            Kind::Button,
            Some(parent),
            &[("width", 40), ("height", 24)],
        )
    };
    let mut scene = Scene {
        nodes: vec![
            node(1, Kind::Row, None, &[("start", 0), ("overflow", 1)]),
            node(
                2,
                Kind::Column,
                Some(0),
                &[("start", 0), ("width", 40), ("height", 48), ("overflow", 2)],
            ),
            button(3, 1),
            button(4, 1),
            button(5, 1),
            node(
                6,
                Kind::Column,
                Some(0),
                &[("start", 0), ("width", 40), ("height", 48), ("overflow", 2)],
            ),
            button(7, 5),
            button(8, 5),
            button(9, 5),
        ],
        ..Scene::default()
    };
    scene.reindex();
    let mut painter = Painter::default();
    painter.prepare(&scene, (80, 48), 1.0);
    assert_eq!(painter.hit(20.0, 12.0), Some(3));
    assert_eq!(painter.hit(60.0, 12.0), Some(7));
    assert_eq!(painter.scrollbar_owner(Some(3)), Some(2));
    assert_eq!(painter.scrollbar_owner(Some(7)), Some(6));
    assert_eq!(painter.scrollbar_owner(Some(1)), None);
    assert!(painter.scroll_at(20.0, 36.0, 100.0));
    assert_eq!(painter.hit(20.0, 36.0), Some(5));
    assert_eq!(painter.hit(60.0, 12.0), Some(7));
    assert_eq!(painter.visible_rect(3), None);

    // Moving the pane preserves its offset, replacing it does not.
    scene.nodes[1..].rotate_left(4);
    for i in 0..2 {
        let pane = 1 + i * 4;
        for child in &mut scene.nodes[pane + 1..pane + 4] {
            child.parent = Some(pane);
        }
    }
    scene.reindex();
    painter.structure_changed(&scene);
    painter.prepare(&scene, (80, 48), 1.0);
    assert_eq!(painter.hit(60.0, 36.0), Some(5));
    scene.nodes[5].id = 10;
    scene.nodes[1..].rotate_right(4);
    for child in &mut scene.nodes[2..5] {
        child.parent = Some(1);
    }
    for child in &mut scene.nodes[6..] {
        child.parent = Some(5);
    }
    scene.reindex();
    painter.structure_changed(&scene);
    painter.prepare(&scene, (80, 48), 1.0);
    assert!(painter.access_scroll(2).is_none());
    assert_eq!(painter.access_scroll(10).unwrap().0.y, 0.);
    assert!(painter.scroll_at(20.0, 36.0, 100.0));

    scene.nodes.remove(4);
    for node in &mut scene.nodes[5..] {
        node.parent = Some(4);
    }
    scene.reindex();
    painter.structure_changed(&scene);
    painter.prepare(&scene, (80, 48), 1.0);
    assert_eq!(painter.hit(20.0, 12.0), Some(3));
    assert!(!painter.scroll_at(20.0, 36.0, 100.0));
}

fn scroll_captions() -> Scene {
    let mut scene = Scene::default();
    scene.nodes.push(node(
        1,
        Kind::Column,
        None,
        &[("start", 0), ("overflow", 2)],
    ));
    for i in 0..4 {
        let parent = scene.nodes.len();
        scene.nodes.push(node(
            2 + i * 2,
            Kind::Row,
            Some(0),
            &[("height", 160), ("start", 0)],
        ));
        let mut label = node(
            3 + i * 2,
            Kind::Text,
            Some(parent),
            &[("width", 100), ("height", 40), ("text_wrap", 2)],
        );
        label.text = "A caption too long to fit".into();
        if i == 2 {
            label.attrs.extra_mut().a11y_private = true;
        }
        if i == 3 {
            label.text = label.text.repeat(32);
        }
        scene.nodes.push(label);
    }
    scene.reindex();
    scene
}

#[test]
fn scrolling_plain_rows_realizes_only_revealed_labels_without_shaping() {
    let mut scene = Scene::default();
    scene.nodes.push(node(
        1,
        Kind::Column,
        None,
        &[("start", 0), ("overflow", 2)],
    ));
    for i in 0..1000 {
        let parent = scene.nodes.len();
        scene.nodes.push(node(
            2 + i * 2,
            Kind::Row,
            Some(0),
            &[("height", 52), ("start", 0)],
        ));
        let mut caption = node(3 + i * 2, Kind::Text, Some(parent), &[("text_wrap", 1)]);
        caption.text = if i % 2 == 0 { "Paid" } else { "Order\nshipped" }.into();
        scene.nodes.push(caption);
    }
    scene.reindex();
    let mut lazy = Painter::default();
    let profile = crate::app::FrameProfile::enabled();
    lazy.set_profile(profile.clone());
    let first = pixels(&mut lazy, &scene);
    let mut visible = 0;
    for (_, item) in lazy.nodes.iter() {
        if item.kind == Some(Kind::Text) {
            if positive(item.clip) {
                visible += 1;
                assert!(matches!(item.label, Label::Realized(_)));
            } else {
                assert!(matches!(item.label, Label::Compact(_)));
            }
        }
    }
    assert!((1..=5).contains(&visible));
    profile.take();
    assert!(lazy.scroll_at(10., 10., 520.));
    let revealed = pixels(&mut lazy, &scene);
    let counts = profile.take();
    assert!(counts.text_fitted > 0);
    assert_eq!(counts.text_shaped, 0);

    // Selectability forces eager fitting without changing glyphs or constraints.
    for caption in scene.nodes.iter_mut().skip(2).step_by(2) {
        caption.attrs.selectable = true;
    }
    let mut eager = Painter::default();
    assert!(first == pixels(&mut eager, &scene));
    assert!(eager.scroll_at(10., 10., 520.));
    assert!(revealed == pixels(&mut eager, &scene));
    for (&id, item) in lazy.nodes.iter() {
        assert_eq!(item.rect, eager.nodes[&id].rect);
        assert_eq!(item.label.widths(), eager.nodes[&id].label.widths());
    }
}

#[test]
fn compact_and_eager_wrapping_and_ellipsis_render_identically() {
    for wrap in [1, 2] {
        let mut scene = scroll_captions();
        let mut caption = node(
            5,
            Kind::Text,
            Some(3),
            &[("width", 74), ("text_wrap", wrap)],
        );
        caption.text = "first line\none two three four".into();
        scene.nodes[4] = caption;
        let mut lazy = Painter::default();
        lazy.prepare(&scene, (160, 160), 1.);
        lazy.assert_fresh(&scene, (160, 160), 1.);
        if wrap == 2 {
            assert!(matches!(lazy.nodes[&5].label, Label::Compact(_)));
        }
        assert!(lazy.scroll_at(10., 10., 160.));
        let revealed = pixels(&mut lazy, &scene);
        scene.nodes[4].attrs.selectable = true;
        let mut eager = Painter::default();
        eager.prepare(&scene, (160, 160), 1.);
        assert!(eager.scroll_at(10., 10., 160.));
        assert!(revealed == pixels(&mut eager, &scene));
        let lines = |p: &Painter| p.nodes[&5].label.realized().unwrap().visible().len();
        assert_eq!(lines(&lazy), lines(&eager));
        if wrap == 1 {
            assert!(lines(&lazy) > 2);
        } else {
            assert_eq!(lines(&lazy), 1);
        }
    }
}

#[test]
fn offscreen_label_rechecks_eligibility_without_metric_changes() {
    for change in ["selectable", "click", "spans", "input", "private"] {
        let mut scene = scroll_captions();
        let mut painter = Painter::default();
        let profile = crate::app::FrameProfile::enabled();
        painter.set_profile(profile.clone());
        painter.prepare(&scene, (160, 160), 1.);
        let caption = &mut scene.nodes[4];
        caption.text = "changed".into();
        painter.mark_changed(5, true);
        painter.prepare(&scene, (160, 160), 1.);
        assert!(matches!(painter.nodes[&5].label, Label::Compact(_)));
        profile.take();
        let caption = &mut scene.nodes[4];
        match change {
            "selectable" => caption.attrs.selectable = true,
            "click" => caption.click = Some(Value::Int(0)),
            "spans" => caption.attrs.extra_mut().spans = "v1;7,b".into(),
            "input" => caption.kind = Kind::Input,
            _ => caption.attrs.extra_mut().a11y_private = true,
        }
        painter.mark_changed(5, false);
        painter.prepare(&scene, (160, 160), 1.);
        assert!(
            matches!(painter.nodes[&5].label, Label::Realized(_)),
            "{change}"
        );
        if matches!(change, "selectable" | "click") {
            assert_eq!(profile.take().text_shaped, 0);
        }
        if change == "selectable" {
            painter.set_selection(5, 0, 7);
            assert!(painter.access_selection(5).is_some());
            assert!(painter.text_position(5, 0., 160.).is_some());
        }
        painter.assert_fresh(&scene, (160, 160), 1.);
    }
}

#[test]
fn scroll_fits_only_revealed_captions_and_preserves_truncated_pixels() {
    let scene = scroll_captions();
    let mut painter = Painter::default();
    let profile = crate::app::FrameProfile::enabled();
    painter.set_profile(profile.clone());
    let first = pixels(&mut painter, &scene);
    let counts = || {
        let c = profile.take();
        (c.text_fitted, c.text_ellipsized)
    };
    assert_eq!(counts(), (1, 1));
    assert!(matches!(painter.nodes[&5].label, Label::Compact(_)));
    for id in [7, 9] {
        assert!(matches!(painter.nodes[&id].label, Label::Realized(_)));
    }
    painter.mark_changed(5, true);
    painter.prepare(&scene, (160, 160), 1.);
    assert_eq!(counts(), (0, 0));
    for _ in 0..3 {
        assert!(painter.scroll_at(10., 10., 160.));
        assert_eq!(counts(), (1, 1));
        let next = pixels(&mut painter, &scene);
        // Ignore the moving scrollbar at the right edge.
        for (a, b) in first.chunks_exact(640).zip(next.chunks_exact(640)) {
            assert!(a[..480] == b[..480]);
        }
        assert_eq!(counts(), (0, 0));
    }
}

#[test]
fn preview_fits_a_culled_descendant_before_painting() {
    let scene = scroll_captions();
    let mut painter = Painter::default();
    let profile = crate::app::FrameProfile::enabled();
    painter.set_profile(profile.clone());
    let plain = pixels(&mut painter, &scene);
    assert!(painter.visible_rect(5).is_none());
    assert!(matches!(painter.nodes[&5].label, Label::Compact(_)));
    profile.take();
    painter.drag_ghost = Some(DragGhost {
        source: 4,
        position: Point::new(0., 50.),
        origin: Vec2::ZERO,
    });
    let preview = pixels(&mut painter, &scene);
    assert_eq!(profile.take().text_ellipsized, 1);
    assert!(matches!(painter.nodes[&5].label, Label::Realized(_)));
    assert!(preview != plain);
    painter.drag_ghost.as_mut().unwrap().source = 2;
    assert!(preview == pixels(&mut painter, &scene));
}

#[test]
fn revealing_focused_input_preserves_caret_scroll() {
    let mut scene = scroll_captions();
    let mut input = node(
        5,
        Kind::Input,
        Some(3),
        &[("width", 80), ("height", 40), ("text_wrap", 2)],
    );
    input.text = "long editable text with caret at the end".into();
    scene.nodes[4] = input;
    scene.reindex();
    let mut painter = Painter::default();
    painter.set_focus(Some(5));
    painter.prepare(&scene, (160, 160), 1.);
    assert!(painter.visible_rect(5).is_none());
    let state = |p: &Painter| {
        let label = p.nodes[&5].label.realized().unwrap();
        (label.offset, label.caret.unwrap())
    };
    let before = state(&painter);
    assert!(before.0.x < 0.);
    assert!(before.1.x1 <= 80.);
    painter.reveal(5);
    assert!(painter.visible_rect(5).is_some());
    assert_eq!(state(&painter), before);
}

#[test]
fn clipped_rows_can_be_revealed_and_hit_after_scrolling_both_ways() {
    let mut scene = Scene::default();
    scene.nodes.push(node(
        1,
        Kind::Column,
        None,
        &[("start", 0), ("cross", 1), ("overflow", 2)],
    ));
    for i in 0..1000 {
        let parent = scene.nodes.len();
        scene.nodes.push(node(
            2 + i * 2,
            Kind::Row,
            Some(0),
            &[("height", 24), ("start", 0)],
        ));
        scene.nodes.push(node(
            3 + i * 2,
            Kind::Button,
            Some(parent),
            &[("width", 64), ("height", 24)],
        ));
    }
    scene.reindex();
    let mut painter = Painter::default();
    painter.prepare(&scene, (100, 96), 1.0);
    assert_eq!(painter.visible_rect(2001), None);
    assert_eq!(painter.hit(10.0, 12.0), Some(3));
    for (target, y) in [(2001, 84.0), (3, 12.0)] {
        painter.reveal(target);
        assert_eq!(painter.hit(10.0, y), Some(target));
        assert_eq!(painter.hit_node(10.0, y), Some(target));
        assert_eq!(painter.local_position(target, 10.0, y), Some((10.0, 12.0)));
        assert!(painter.visible.len() <= 9);
    }
    assert!(painter.scroll_at(10.0, 12.0, 25.0));
    assert_eq!(painter.visible_rect(3), None);
    assert_eq!(painter.local_position(3, 10.0, 12.0), Some((10.0, 37.0)));
}

#[test]
fn moving_a_button_into_a_modal_updates_inherited_text_and_hits() {
    let mut root = node(1, Kind::Row, None, &[("start", 0)]);
    root.attrs.extra_mut().contrast = "normal".into();
    let mut button = node(3, Kind::Button, Some(1), &[]);
    button.text = "Open".into();
    let mut modal = node(
        4,
        Kind::Column,
        Some(0),
        &[("width", 112), ("text_size", 32), ("text_color", 0x2478aa)],
    );
    modal.attrs.modal = true;
    let mut scene = Scene {
        nodes: vec![
            root,
            node(2, Kind::Column, Some(0), &[("width", 112)]),
            button,
            modal,
        ],
        ..Scene::default()
    };
    scene.reindex();
    let mut painter = Painter::default();
    painter.prepare(&scene, (256, 108), 1.0);

    let before = painter.rect(3).unwrap().height();
    let (x, y) = painter.center(3);
    assert_eq!(painter.hit(x, y), None);

    scene.nodes.swap(2, 3);
    scene.nodes[3].parent = Some(2);
    scene.reindex();
    painter.structure_changed(&scene);
    painter.prepare(&scene, (256, 108), 1.0);

    assert!(painter.rect(3).unwrap().height() > before);
    assert_eq!(
        painter.nodes[&3].style.ink,
        Some(Color::from_rgb8(0x24, 0x78, 0xaa))
    );
    let (x, y) = painter.center(3);
    assert_eq!(painter.hit(x, y), Some(3));

    scene.nodes[2].attrs.disabled = true;
    painter.invalidate(4);
    painter.prepare(&scene, (256, 108), 1.0);
    assert_eq!(painter.hit(x, y), None);
}

fn check_resize(painter: &mut Painter, scene: &Scene, size: (u32, u32), scale: f64, styled: u64) {
    let profile = crate::app::FrameProfile::enabled();
    painter.set_profile(profile.clone());
    painter.prepare(scene, size, scale);
    assert_eq!(profile.take().nodes_styled, styled, "{size:?} at {scale}");
    painter.assert_fresh(scene, size, scale);
}

impl Painter {
    pub fn refresh_visits(&self) -> usize {
        self.refresh_visits
    }

    pub fn assert_fresh(&self, scene: &Scene, size: (u32, u32), scale: f64) {
        use parley::PositionedLayoutItem;
        let painter = self;

        let mut fresh = Painter::default();
        fresh.set_system_dark(painter.system_dark);
        fresh.set_system_high_contrast(painter.system_high_contrast);
        fresh.set_system_locale(&painter.system_locale);
        fresh.interaction = painter.interaction;
        fresh.selection = painter.selection;
        if let Some(preedit) = &painter.preedit {
            fresh.set_preedit(preedit.id, preedit.text.clone(), preedit.cursor);
        }
        fresh.prepare(scene, size, scale);
        if let Some(id) = painter.interaction.focused {
            assert_eq!(painter.caret_rect(id), fresh.caret_rect(id));
            assert_eq!(painter.access_selection(id), fresh.access_selection(id));
        }
        assert_eq!(painter.order, fresh.order);
        assert_eq!(painter.visible_ids(), fresh.visible_ids());
        for &id in &fresh.order {
            let (a, b) = (&painter.nodes[&id], &fresh.nodes[&id]);
            assert_eq!(a.style, b.style, "style of {id}");
            assert_eq!(
                a.solver.unrounded_layout, b.solver.unrounded_layout,
                "unrounded layout of {id}"
            );
            assert_eq!(
                a.solver.final_layout, b.solver.final_layout,
                "rounded layout of {id}"
            );
            assert_eq!(a.state_mask, b.state_mask);
            assert_eq!(a.rect, b.rect);
            assert_eq!(a.location, b.location);
            assert_eq!(a.subtree_bounds, b.subtree_bounds);
            assert_eq!(a.clip, b.clip);
            assert_eq!(painter.rect(id), fresh.rect(id));
            assert_eq!((a.scroll_min, a.scroll_max), (b.scroll_min, b.scroll_max));
            let text = |label: &TextBlock| {
                let layout = label.visible();
                let mut glyphs = Vec::new();
                for line in layout.lines() {
                    for entry in line.items() {
                        if let PositionedLayoutItem::GlyphRun(run) = entry {
                            glyphs.extend(run.positioned_glyphs().map(|g| (g.id, g.x, g.y)));
                        }
                    }
                }
                (
                    label.offset,
                    layout.len(),
                    layout.full_width(),
                    layout.height(),
                    glyphs,
                )
            };
            assert_eq!(a.label.widths(), b.label.widths());
            if positive(a.clip) || a.eager_fit() || painter.interaction.focused == Some(id) {
                assert_eq!(a.label.realized().map(text), b.label.realized().map(text));
            }
            assert_eq!(a.blocked, b.blocked);
            assert_eq!(a.interactive, b.interactive);
        }
    }
}

#[test]
fn height_resize_reflows_percentage_and_flex_children_without_styling() {
    let mut half = node(2, Kind::Column, Some(0), &[]);
    let mut style = glui_bytecode::Style::default();
    style
        .property(StyleRule::default(), "height", [50, 1, 0, 0])
        .unwrap();
    half.style = style.into();
    let mut scene = Scene {
        nodes: vec![
            node(1, Kind::Column, None, &[]),
            half,
            node(
                3,
                Kind::Column,
                Some(0),
                &[("height", 100), ("grow", 1), ("shrink", 1)],
            ),
        ],
        ..Scene::default()
    };
    scene.reindex();
    let mut painter = Painter::default();
    painter.prepare(&scene, (300, 200), 1.);
    for height in [400, 120] {
        check_resize(&mut painter, &scene, (300, height), 1., 0);
        for id in [2, 3] {
            assert_eq!(painter.rect(id).unwrap().height(), f64::from(height / 2));
        }
    }
}

#[test]
fn width_resize_refits_text_and_preserves_fixed_fragments() {
    let base = StyleRule::default();
    let label = |id, wrap| {
        let mut label = node(id, Kind::Text, Some(0), &[]);
        let mut style = glui_bytecode::Style::default();
        style.property(base, "width", [75, 1, 0, 0]).unwrap();
        style.property(base, "text_wrap", [wrap, 0, 0, 0]).unwrap();
        style
            .property(
                base.and("min_width", 160).unwrap(),
                "text_size",
                [16, 0, 0, 0],
            )
            .unwrap();
        label.text = "A long caption with several words to wrap or truncate".into();
        label.style = style.into();
        label
    };
    let mut scene = Scene {
        nodes: vec![
            node(1, Kind::Column, None, &[("start", 0)]),
            node(
                2,
                Kind::Column,
                Some(0),
                &[("border", 2), ("width", 40), ("height", 40)],
            ),
            label(3, 1),
            label(4, 2),
        ],
        ..Scene::default()
    };
    scene.reindex();
    let mut painter = Painter::default();
    painter.paint(
        &scene,
        &mut PaintFragment::new(),
        (800, 500),
        1.,
        None,
        None,
        None,
    );
    let lines = |p: &Painter| p.nodes[&3].label.realized().unwrap().visible().len();
    let width = |p: &Painter| p.nodes[&4].label.realized().unwrap().visible().full_width();
    let original = (lines(&painter), width(&painter));
    assert!(painter.nodes[&2].fragment.borrow().is_some());
    check_resize(&mut painter, &scene, (160, 500), 1., 0);
    assert_eq!(painter.rect(3).unwrap().width(), 120.);
    assert!(lines(&painter) > original.0 && width(&painter) < original.1);
    assert!(painter.nodes[&2].fragment.borrow().is_some());
    check_resize(&mut painter, &scene, (800, 500), 1., 0);
    assert_eq!((lines(&painter), width(&painter)), original);
}

#[test]
fn fractional_breakpoints_only_restyle_crossings_and_changed_inheritance() {
    let base = StyleRule::default();
    let wide = base.and("min_width", 200).unwrap();
    let mut parent = node(2, Kind::Column, Some(0), &[]);
    parent.attrs.extra_mut().direction = "rtl".into();
    let mut style = glui_bytecode::Style::default();
    style.token(base, "accent", 0x112233).unwrap();
    style.token(wide, "accent", 0x440033).unwrap();
    style.property(wide, "text_size", [24, 0, 0, 0]).unwrap();
    style
        .property(base.and("max_width", 200).unwrap(), "padding", [8, 0, 0, 0])
        .unwrap();
    parent.style = style.into();
    let mut label = node(4, Kind::Text, Some(2), &[]);
    let mut style = glui_bytecode::Style::default();
    style.color_token(base, "text_color", "accent").unwrap();
    label.style = style.into();
    label.text = "caption".into();
    let mut scene = Scene {
        nodes: vec![
            node(1, Kind::Column, None, &[]),
            parent,
            node(3, Kind::Column, Some(1), &[]),
            label,
            node(5, Kind::Button, Some(0), &[("height", 40)]),
        ],
        ..Scene::default()
    };
    scene.reindex();
    let mut painter = Painter::default();
    painter.prepare(&scene, (399, 400), 2.);
    let ink = painter.nodes[&4].style.ink;
    check_resize(&mut painter, &scene, (400, 400), 2., 3);
    assert_ne!(painter.nodes[&4].style.ink, ink);
    assert!(painter.nodes[&4].style.rtl);
    // Just above the inclusive maximum only padding changes.
    for (width, styled) in [(401, 1), (420, 0), (400, 1), (399, 3)] {
        check_resize(&mut painter, &scene, (width, 400), 2., styled);
    }
}

#[test]
fn dpi_resize_upgrades_visible_svg_pixels_without_changing_logical_size() {
    use base64::{Engine, engine::general_purpose::STANDARD};

    let mut image = node(2, Kind::Column, Some(0), &[("width", 48), ("height", 48)]);
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><circle cx="8" cy="8" r="6"/></svg>"#;
    image.attrs.extra_mut().image = format!("data:image/svg+xml;base64,{}", STANDARD.encode(svg));
    let mut scene = Scene {
        nodes: vec![node(1, Kind::Column, None, &[]), image],
        ..Scene::default()
    };
    scene.reindex();
    let mut painter = Painter::default();
    for (scale, pixels) in [(1., 64), (2., 128)] {
        painter.prepare(&scene, (200, 200), scale);
        let deadline = Instant::now() + crate::time::Duration::from_secs(5);
        while painter.asset_deadline().is_some() {
            assert!(Instant::now() < deadline, "SVG decoding timed out");
            painter.poll_assets();
            std::thread::yield_now();
        }
        painter.paint(
            &scene,
            &mut PaintFragment::new(),
            (200, 200),
            scale,
            None,
            None,
            None,
        );
        let list = parity(&mut painter, &scene, (200, 200), scale, None, None);
        assert_eq!(list.census().images, 1);
        let item = &painter.nodes[&2];
        let slot = item.asset.as_ref().unwrap();
        let asset = slot.ready().unwrap();
        let Asset::Raster(brush, size) = &*asset else {
            panic!()
        };
        assert_eq!(brush.image.width, pixels);
        assert_eq!(size.width, 16.);
        assert_eq!(item.rect.width(), 48. * scale);
        assert_eq!(
            item.fragment.borrow().as_ref().unwrap().1,
            slot.revision.get()
        );
    }
}

#[test]
fn dpi_theme_and_contrast_refresh_inherited_styles_and_scaled_content() {
    let mut root = node(1, Kind::Column, None, &[]);
    root.attrs.extra_mut().contrast = "normal".into();
    let mut style = glui_bytecode::Style::default();
    let base = StyleRule::default();
    style.property(base, "theme", [0; 4]).unwrap();
    style.color_token(base, "background", "surface").unwrap();
    style.color_token(base, "text_color", "muted").unwrap();
    root.style = style.into();
    let mut label = node(2, Kind::Text, Some(0), &[("border", 2)]);
    label.text = "Scaled caption".into();
    let mut scene = Scene {
        nodes: vec![
            root,
            label,
            node(
                3,
                Kind::Column,
                Some(0),
                &[("border", -1), ("width", 48), ("height", 48)],
            ),
        ],
        ..Scene::default()
    };
    scene.reindex();
    let mut painter = Painter::default();
    painter.paint(
        &scene,
        &mut PaintFragment::new(),
        (320, 200),
        1.,
        None,
        None,
        None,
    );
    assert!(painter.nodes[&3].fragment.borrow().is_some());
    check_resize(&mut painter, &scene, (640, 400), 2., 3);
    assert!(painter.nodes[&3].fragment.borrow().is_none());
    assert_eq!(content_rect(&painter.nodes[&3], 2.).width(), 94.);
    let light = painter.nodes[&2].style.ink;
    painter.set_system_dark(true);
    check_resize(&mut painter, &scene, (640, 400), 2., 3);
    assert_ne!(painter.nodes[&2].style.ink, light);
    scene.nodes[0].attrs.extra_mut().contrast = "high".into();
    painter.invalidate(1);
    check_resize(&mut painter, &scene, (641, 400), 2., 3);
    assert!(painter.nodes[&2].style.high_contrast);
    scene.nodes[0].attrs.extra_mut().contrast.clear();
    scene.nodes[2].attrs.extra_mut().contrast = "normal".into();
    painter.invalidate(1);
    painter.invalidate(3);
    painter.prepare(&scene, (641, 400), 2.);
    for high in [true, false] {
        painter.set_system_high_contrast(high);
        assert!(painter.refresh_all);
        painter.prepare(&scene, (641, 400), 2.);
        assert_eq!(painter.nodes[&2].style.high_contrast, high);
        assert!(!painter.nodes[&3].style.high_contrast);
        painter.set_system_high_contrast(high);
        assert!(!painter.refresh_all);
    }
}

#[test]
fn responsive_grid_uses_logical_width_and_transformed_hit_geometry() {
    let child = |id| node(id, Kind::Button, Some(0), &[("width", 32), ("height", 20)]);
    let mut root = node(1, Kind::Column, None, &[]);
    let mut style = glui_bytecode::Style::default();
    style
        .property(StyleRule::default(), "layout", [1, 0, 0, 0])
        .unwrap();
    let wide = StyleRule::default().and("min_width", 80).unwrap();
    style.property(wide, "layout", [2, 0, 0, 0]).unwrap();
    root.style = style.into();
    let mut scene = Scene {
        nodes: vec![root, child(2), child(3)],
        ..Scene::default()
    };
    scene.reindex();
    let mut painter = Painter::default();
    painter.prepare(&scene, (100, 100), 2.0);
    assert!(painter.rect(2).unwrap().y0 < painter.rect(3).unwrap().y0);
    painter.prepare(&scene, (200, 100), 2.0);
    let (first, second) = (painter.rect(2).unwrap(), painter.rect(3).unwrap());
    assert_eq!(first.y0, second.y0);
    assert!(first.x1 <= second.x0);
    let mut translated = glui_bytecode::Style::default();
    translated
        .property(StyleRule::default(), "width", [32, 0, 0, 0])
        .unwrap();
    translated
        .property(StyleRule::default(), "height", [20, 0, 0, 0])
        .unwrap();
    translated
        .property(StyleRule::default(), "translate", [-8, 0, 0, 0])
        .unwrap();
    scene.nodes[2].style = translated.into();
    painter.invalidate(3);
    painter.prepare(&scene, (200, 100), 2.0);
    let (x, y) = painter.center(3);
    assert_eq!(painter.hit(x, y), Some(3));
    assert_eq!(painter.rect(3).unwrap().x0, second.x0 - 16.0);
}

#[test]
fn local_transform_can_bring_an_overflowing_child_back_into_view() {
    let button = |dx| {
        node(
            3,
            Kind::Button,
            Some(2),
            &[("width", 36), ("height", 24), ("translate", dx)],
        )
    };
    let mut scene = Scene {
        nodes: vec![
            node(1, Kind::Row, None, &[("start", 0), ("overflow", 1)]),
            node(4, Kind::Row, Some(0), &[("width", 140)]),
            node(2, Kind::Row, Some(0), &[("width", 36), ("height", 24)]),
            button(0),
        ],
        ..Scene::default()
    };
    scene.reindex();
    let mut painter = Painter::default();
    painter.prepare(&scene, (100, 24), 1.0);
    assert_eq!(painter.visible_rect(3), None);
    for (offset, expected) in [(-120, Some(3)), (0, None)] {
        scene.nodes[3] = button(offset);
        painter.mark_changed(3, false);
        painter.prepare(&scene, (100, 24), 1.0);
        assert_eq!(painter.hit(30.0, 12.0), expected);
    }
}

#[test]
fn hover_visual_change_respects_the_prepared_logical_viewport() {
    let mut responsive = node(3, Kind::Button, Some(0), &[]);
    let mut style = glui_bytecode::Style::default();
    for (field, value) in [("width", 20), ("height", 20)] {
        style
            .property(StyleRule::default(), field, [value, 0, 0, 0])
            .unwrap();
    }
    let hover_wide = StyleRule::default()
        .and("hover", 0)
        .unwrap()
        .and("min_width", 80)
        .unwrap();
    style
        .property(hover_wide, "translate", [12, 0, 0, 0])
        .unwrap();
    responsive.style = style.into();
    let mut scene = Scene {
        nodes: vec![
            node(1, Kind::Row, None, &[]),
            node(2, Kind::Button, Some(0), &[("width", 20), ("height", 20)]),
            responsive,
        ],
        ..Scene::default()
    };
    scene.reindex();

    let mut painter = Painter::default();
    assert!(painter.hover_affects_paint(2));
    painter.prepare(&scene, (120, 80), 2.0);
    assert!(!painter.hover_affects_paint(2));
    assert!(!painter.hover_affects_paint(3));
    assert!(painter.hover_affects_paint(99));

    let before = painter.bounds_for(3);
    painter.set_hover(Some(3));
    painter.prepare(&scene, (120, 80), 2.0);
    assert_eq!(painter.bounds_for(3), before);

    painter.prepare(&scene, (200, 80), 2.0);
    assert!(painter.hover_affects_paint(3));
    let moved = painter.rect(3).unwrap();
    painter.set_hover(None);
    painter.prepare(&scene, (200, 80), 2.0);
    let resting = painter.rect(3).unwrap();
    assert_eq!(moved.x0 - resting.x0, 24.0);
    let edge = Point::new(resting.x0 + 1.0, resting.center().y);
    assert_eq!(painter.hit(edge.x, edge.y), Some(3));
    painter.set_hover(Some(3));
    painter.prepare(&scene, (200, 80), 2.0);
    assert_ne!(painter.hit(edge.x, edge.y), Some(3));

    painter.invalidate(2);
    assert!(painter.hover_affects_paint(2));
    painter.prepare(&scene, (200, 80), 2.0);
    assert!(!painter.hover_affects_paint(2));
}

#[test]
fn hover_ink_reaches_nested_text_and_focus_visible_changes_its_layout() {
    let mut card = node(2, Kind::Column, Some(0), &[]);
    card.click = Some(Value::Int(0));
    let mut card_style = glui_bytecode::Style::default();
    let hover = StyleRule::default().and("hover", 0).unwrap();
    card_style
        .property(hover, "text_color", [0xc03142, 0, 0, 0])
        .unwrap();
    card.style = card_style.into();
    let mut caption = node(4, Kind::Button, Some(2), &[]);
    let mut caption_style = glui_bytecode::Style::default();
    let focus_visible = StyleRule::default().and("focus_visible", 0).unwrap();
    caption_style
        .property(focus_visible, "text_size", [32, 0, 0, 0])
        .unwrap();
    caption.style = caption_style.into();
    caption.text = "Open details".into();
    let mut root = node(1, Kind::Column, None, &[("start", 0), ("cross", 4)]);
    root.attrs.extra_mut().contrast = "normal".into();
    let mut scene = Scene {
        nodes: vec![root, card, node(3, Kind::Column, Some(1), &[]), caption],
        ..Scene::default()
    };
    scene.reindex();

    let mut painter = Painter::default();
    painter.prepare(&scene, (260, 180), 1.0);
    let resting = painter.rect(4).unwrap();
    let original_ink = painter.nodes[&4].style.ink;
    assert!(painter.hover_affects_paint(2));

    painter.set_hover(Some(2));
    painter.prepare(&scene, (260, 180), 1.0);
    assert_eq!(painter.rect(4), Some(resting));
    assert_eq!(
        painter.nodes[&4].style.ink,
        Some(Color::from_rgb8(0xc0, 0x31, 0x42))
    );

    painter.set_focus(Some(4));
    painter.prepare(&scene, (260, 180), 1.0);
    assert!(painter.rect(4).unwrap().height() > resting.height());

    // Apply both changes before preparation, with one candidate below the other.
    painter.set_hover(None);
    painter.set_focus_visible(false);
    painter.prepare(&scene, (260, 180), 1.0);
    assert_eq!(painter.rect(4), Some(resting));
    assert_eq!(painter.nodes[&4].style.ink, original_ink);
}

#[test]
fn interaction_layout_updates_stacked_child_hits() {
    let mut root = node(1, Kind::Column, None, &[]);
    let mut style = glui_bytecode::Style::default();
    let hover = StyleRule::default().and("hover", 0).unwrap();
    style
        .property(StyleRule::default(), "start", [0; 4])
        .unwrap();
    style.property(hover, "layout", [65, 0, 0, 0]).unwrap();
    root.style = style.into();
    root.click = Some(Value::Int(0));
    let mut scene = Scene {
        nodes: vec![
            root,
            node(2, Kind::Button, Some(0), &[("width", 36), ("height", 24)]),
            node(3, Kind::Button, Some(0), &[("width", 36), ("height", 24)]),
        ],
        ..Scene::default()
    };
    scene.reindex();

    let mut painter = Painter::default();
    painter.prepare(&scene, (72, 60), 1.0);
    let (x, y) = painter.center(2);
    assert_eq!(painter.hit(x, y), Some(2));
    painter.set_hover(Some(1));
    painter.prepare(&scene, (72, 60), 1.0);
    assert_eq!(painter.rect(2), painter.rect(3));
    let (x, y) = painter.center(2);
    assert_eq!(painter.hit(x, y), Some(3));
    painter.set_hover(None);
    painter.prepare(&scene, (72, 60), 1.0);
    let (x, y) = painter.center(2);
    assert_eq!(painter.hit(x, y), Some(2));
}

#[test]
fn textarea_scroll_survives_focus_and_bubbles_remaining_delta() {
    let mut input = node(2, Kind::Input, Some(0), &[("width", 100), ("height", 48)]);
    input.attrs.extra_mut().mode = "multiline".into();
    input.text = "line\n".repeat(20);
    let mut scene = Scene {
        nodes: vec![
            node(1, Kind::Column, None, &[("start", 0), ("overflow", 2)]),
            input,
            node(3, Kind::Button, Some(0), &[("height", 96)]),
        ],
        ..Scene::default()
    };
    scene.reindex();
    let mut painter = Painter::default();
    painter.set_focus(Some(2));
    painter.set_selection(2, 0, 0);
    let prepare = |p: &mut Painter, scene: &Scene| p.prepare(scene, (110, 60), 1.);
    prepare(&mut painter, &scene);
    let y = |p: &Painter| p.nodes[&2].label.realized().unwrap().offset.y;
    let top = y(&painter);
    let max = f64::from(
        painter.nodes[&2]
            .label
            .realized()
            .unwrap()
            .layout()
            .height(),
    ) - content_rect(&painter.nodes[&2], 1.).height();
    assert!(max > 20.);
    assert!(painter.scroll_at(10., 10., 20.));
    for focus in [None, Some(2)] {
        painter.set_focus(focus);
        prepare(&mut painter, &scene);
        assert_eq!(y(&painter), top - 20.);
    }
    assert!(painter.scroll_at(10., 10., max - 15.));
    assert_eq!(y(&painter), top - max);
    assert_eq!(painter.nodes[&1].scroll.y, 5.);
    assert!(painter.scroll_at(10., 10., 5.));
    assert_eq!(painter.nodes[&1].scroll.y, 10.);
    assert!(painter.scroll_at(10., 10., -max));
    assert_eq!(y(&painter), top);
    assert!(painter.scroll_at(10., 10., -10.));
    assert_eq!(painter.nodes[&1].scroll.y, 0.);
    painter.scroll_at(10., 10., 20.);
    scene.nodes[1].text = "short".into();
    painter.invalidate(2);
    prepare(&mut painter, &scene);
    assert_eq!(y(&painter), top);
}

#[test]
fn password_geometry_reports_original_bytes_and_masks_composition() {
    let mut input = node(2, Kind::Input, Some(0), &[("width", 116), ("height", 36)]);
    input.attrs.extra_mut().mode = "password".into();
    input.text = "中a👩‍💻".into();
    let len = input.text.len();
    let mut scene = Scene {
        nodes: vec![node(1, Kind::Column, None, &[]), input],
        ..Scene::default()
    };
    scene.reindex();
    let mut painter = Painter::default();
    painter.set_focus(Some(2));
    painter.set_selection(2, 3, 4);
    assert_eq!(painter.caret_rect(2), None);
    painter.prepare(&scene, (160, 80), 1.0);
    let (x, y) = painter.center(2);
    assert_eq!(painter.text_position(2, x - 300.0, y), Some(0));
    assert_eq!(painter.text_position(2, x + 300.0, y), Some(len));
    painter.set_preedit(2, "事".into(), Some(3));
    painter.prepare(&scene, (160, 80), 1.0);
    assert_eq!(painter.preedit.as_ref().unwrap().combined, "•••");
    assert!(painter.caret_rect(2).is_some());
    scene.nodes[1].text = "中a".into();
    painter.invalidate(2);
    painter.prepare(&scene, (160, 80), 1.);
    let mut fresh = Painter::default();
    fresh.set_focus(Some(2));
    fresh.set_selection(2, 3, 4);
    fresh.set_preedit(2, "事".into(), Some(3));
    fresh.prepare(&scene, (160, 80), 1.);
    assert_eq!(painter.preedit.as_ref().unwrap().combined, "••");
    assert_eq!(painter.caret_rect(2), fresh.caret_rect(2));
    assert_eq!(painter.access_selection(2), fresh.access_selection(2));
}

#[test]
fn fractional_dpi_keeps_inset_indicators_and_icons_optically_centered() {
    for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
        // Odd-parity 36x20 switch track + 16x16 thumb (at 1.75x: 35 - 28 = 7px),
        // 16x16 bordered checkbox + 12x12 vector icon, and full-height progress fill.
        let mut icon = node(5, Kind::Column, Some(3), &[("width", 12), ("height", 12)]);
        icon.attrs.extra_mut().image = "icon:check".into();
        let mut fill_node = node(
            7,
            Kind::Column,
            Some(5),
            &[("width", 50), ("radius", 9999), ("background", 0x171717)],
        );
        let mut fill_style = glui_bytecode::Style::default();
        fill_style
            .property(StyleRule::default(), "width", [50, 0, 0, 0])
            .unwrap();
        fill_style
            .property(StyleRule::default(), "height", [100, 1, 0, 0])
            .unwrap();
        fill_style
            .property(StyleRule::default(), "radius", [9999, 0, 0, 0])
            .unwrap();
        fill_style
            .property(StyleRule::default(), "background", [0x171717, 0, 0, 0])
            .unwrap();
        fill_node.style = fill_style.into();
        let mut scene = Scene {
            nodes: vec![
                node(1, Kind::Column, None, &[("gap", 8)]),
                node(
                    2,
                    Kind::Row,
                    Some(0),
                    &[
                        ("width", 36),
                        ("height", 20),
                        ("padding", 2),
                        ("radius", 9999),
                        ("background", 0x71717A),
                        ("main", 1),
                        ("cross", 2),
                    ],
                ),
                node(
                    3,
                    Kind::Column,
                    Some(1),
                    &[
                        ("width", 16),
                        ("height", 16),
                        ("radius", 9999),
                        ("background", 0xFFFFFF),
                    ],
                ),
                node(
                    4,
                    Kind::Column,
                    Some(0),
                    &[
                        ("width", 16),
                        ("height", 16),
                        ("border", 1),
                        ("radius", 4),
                        ("cross", 2),
                        ("main", 2),
                    ],
                ),
                icon,
                node(
                    6,
                    Kind::Row,
                    Some(0),
                    &[
                        ("width", 100),
                        ("height", 7),
                        ("radius", 9999),
                        ("background", 0xE5E5E5),
                        ("overflow", 1),
                    ],
                ),
                fill_node,
                node(
                    8,
                    Kind::Row,
                    Some(0),
                    &[
                        ("width", 36),
                        ("height", 20),
                        ("padding", 2),
                        ("radius", 9999),
                        ("background", 0x171717),
                        ("main", 3),
                        ("cross", 2),
                    ],
                ),
                node(
                    9,
                    Kind::Column,
                    Some(7),
                    &[
                        ("width", 16),
                        ("height", 16),
                        ("radius", 9999),
                        ("background", 0xFFFFFF),
                    ],
                ),
            ],
            ..Default::default()
        };
        scene.reindex();
        let mut painter = Painter::default();
        let size = ((200. * scale) as u32, (200. * scale) as u32);
        painter.prepare(&scene, size, scale);

        let track = &painter.nodes[&2];
        let thumb = &painter.nodes[&3];
        let top = thumb.location.y;
        let bottom = track.rect.height() - (thumb.location.y + thumb.rect.height());
        assert!(
            (top - bottom).abs() < 1e-4,
            "switch off thumb off-center at {scale}x: top={top} bottom={bottom}"
        );
        let track_on = &painter.nodes[&8];
        let thumb_on = &painter.nodes[&9];
        let right_gap = track_on.rect.width() - (thumb_on.location.x + thumb_on.rect.width());
        assert!(
            (thumb.location.x - right_gap).abs() < 1e-4,
            "switch on/off horizontal inset mismatch at {scale}x: left={} right={right_gap}",
            thumb.location.x
        );

        let checkbox = &painter.nodes[&4];
        let check = &painter.nodes[&5];
        let c_top = check.location.y;
        let c_bottom = checkbox.rect.height() - (check.location.y + check.rect.height());
        let c_left = check.location.x;
        let c_right = checkbox.rect.width() - (check.location.x + check.rect.width());
        assert!(
            (c_top - c_bottom).abs() < 1e-4 && (c_left - c_right).abs() < 1e-4,
            "checkbox icon off-center at {scale}x: ({c_left},{c_right}) ({c_top},{c_bottom})"
        );

        // Full-height progress indicator fills its track edge-to-edge without hairline gaps.
        let progress = &painter.nodes[&6];
        let fill = &painter.nodes[&7];
        assert_eq!(fill.location.y, 0.0, "progress fill y at {scale}x");
        assert_eq!(
            fill.rect.height(),
            progress.rect.height(),
            "progress fill height at {scale}x"
        );
    }
}

#[test]
fn multiline_selection_emits_rounded_lines_and_concave_fillets_with_parity() {
    let mut editor = node(
        2,
        Kind::Input,
        Some(0),
        &[("width", 280), ("height", 120), ("text_size", 14)],
    );
    editor.attrs.extra_mut().mode = "multiline".into();
    editor.text = "glui = { path = \"../packages/glui\" }\nglui_shadcn = { path = \"../packages/glui_shadcn\" }".into();
    let mut scene = Scene {
        nodes: vec![node(1, Kind::Column, None, &[]), editor],
        ..Default::default()
    };
    scene.reindex();
    let mut painter = Painter::default();
    // Select from mid line 1 (`"packages/glui" }`) to mid line 2 (`glui_shadcn = { path = "../pac`).
    // Line 2 starts left of line 1 -> TopLeft open concave fillet (0),
    // Line 1 ends right of line 2 -> BottomRight open concave fillet (2).
    let start = "glui = { path = \"../".len();
    let end = "glui = { path = \"../packages/glui\" }\nglui_shadcn = { path = \"../pac".len();
    painter.set_selection(2, start, end);
    for scale in [1.0, 1.75] {
        let size = ((320. * scale) as u32, (160. * scale) as u32);
        let list = parity(&mut painter, &scene, size, scale, Some(2), None);
        let c = list.census();
        assert!(
            c.rounded >= 2,
            "expected rounded selection lines at {scale}x: {c:?}"
        );
        assert!(
            c.fillets >= 2,
            "expected concave fillets at {scale}x: {c:?}"
        );
    }
}

#[test]
fn hover_inner_border_keeps_button_size_skips_reflow_and_coexists_with_focus_ring() {
    let mut raw = glui_bytecode::Style::default();
    let base = StyleRule::default();
    raw.property(base, "padding", [8, 0, 0, 0]).unwrap();
    raw.property(base, "radius", [6, 0, 0, 0]).unwrap();
    raw.property(base, "corner_shape", [1, 0, 0, 0]).unwrap();
    raw.color_token(base, "background", "danger_surface")
        .unwrap();
    let hover = base.and("hover", 0).unwrap();
    raw.tint(hover, "inner_border", "danger", 100, 1, 0)
        .unwrap();
    let focus = base.and("focus_visible", 0).unwrap();
    raw.tint(focus, "ring", "focus_ring", 100, 2, 2).unwrap();

    let mut btn = node(2, Kind::Button, Some(0), &[]);
    btn.style = raw.into();
    let mut label = node(3, Kind::Text, Some(1), &[("text_size", 14)]);
    label.text = "Destructive".into();
    let mut scene = Scene {
        nodes: vec![node(1, Kind::Column, None, &[]), btn, label],
        ..Default::default()
    };
    scene.reindex();

    let mut painter = Painter::default();
    painter.set_focus_visible(true);
    let resting = parity(&mut painter, &scene, (240, 100), 1.75, Some(2), None);
    let resting_rect = painter.nodes[&2].rect;
    let resting_layouts = painter.layout_runs;
    assert_eq!(resting.census().borders, 0);
    assert_eq!(resting.census().rings, 1);

    use anyrender::ImageRenderer;
    use anyrender_vello_cpu::VelloCpuImageRenderer;
    let mut renderer = VelloCpuImageRenderer::new(240, 100);
    let mut direct = Vec::new();
    let mut lowered = Vec::new();
    let mut hovered = PaintList::default();
    painter.paint_list(
        &scene,
        &mut hovered,
        (240, 100),
        1.75,
        Some(2),
        Some(2),
        None,
    );
    renderer.render_to_vec(
        |target| painter.paint(&scene, target, (240, 100), 1.75, Some(2), Some(2), None),
        &mut direct,
    );
    renderer.reset();
    renderer.render_to_vec(|target| hovered.lower_to(target), &mut lowered);
    assert_eq!(direct, lowered);
    assert_eq!(painter.nodes[&2].rect, resting_rect);
    assert_eq!(painter.layout_runs, resting_layouts);
    assert_eq!(hovered.census().borders, 1);
    assert_eq!(hovered.census().rings, 1);
}
