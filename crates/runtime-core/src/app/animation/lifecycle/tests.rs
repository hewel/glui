use super::*;
use crate::app::{
    App, Effects,
    events::NodeLifecycle,
    input::{Input, editor_package},
    paint::list::PaintList,
};
use crate::session::Portable;
use anyhow::Result;
use glui_bytecode::{
    AttrSource, ClipRef, Content, EasingSpec, FragmentShape, Function, KeyValueSpec as V,
    KeyframeClip, KeyframeStep, Modifier, Op, Package, PlaybackSpec, Site, Slot, SlotKind, Style,
    StyleValue,
    abi::{LifecycleTag, MotionPreferenceTag, ViewTag},
};
use glui_vm::Value;

fn tween(ms: u32) -> TimingSpec {
    TimingSpec::Tween(ms, EasingSpec::Linear)
}

fn fade(ms: u32) -> Style {
    let mut style = Style::default();
    style.push(
        Default::default(),
        StyleValue::EnterFrom(V::Opacity(0), tween(150)),
    );
    style.push(
        Default::default(),
        StyleValue::ExitTo(V::Opacity(0), tween(ms)),
    );
    style
}

fn slot(package: &mut Package, code: Vec<Op>) -> usize {
    let id = package.program.slots.len();
    package.program.slots.push(Slot {
        function: package.program.functions.len() as _,
        kind: SlotKind::Binding,
        reads: None,
        owner: 0,
        inputs: vec![],
    });
    package.program.functions.push(Function {
        name: "binding".into(),
        arity: 1,
        registers: 8,
        code,
        locations: vec![],
    });
    id
}

fn app(package: Package, initial: i64) -> Result<App<Portable>> {
    App::new(
        package,
        Some(Value::Int(initial)),
        1,
        Effects::with_backend(Portable::default()),
        "main",
        None,
    )
}

fn frame(app: &mut App<Portable>, ms: u64) -> Result<()> {
    app.tick_clock(Duration::from_millis(ms))?;
    let mut input = Input::headless();
    app.settle_frame(|app| input.settle_headless(app))
}

fn opacity(app: &App<Portable>, id: NodeId) -> f32 {
    app.painter
        .animations
        .presentation
        .get(&id)
        .and_then(|p| p.opacity)
        .unwrap_or(1.)
}

// The fixture update replaces the model with the callback result. The root
// remains mounted so a repeated completion would be observable.
fn bound(style: Style, reduced: bool) -> Package {
    let mut p = editor_package();
    p.template.styles[0] = style;
    let pref = if reduced {
        MotionPreferenceTag::ForceReduced
    } else {
        MotionPreferenceTag::RespectSystem
    };
    let binding = slot(
        &mut p,
        vec![
            Op::MakeVariant(1, pref as u16, vec![]),
            Op::Int(2, 7),
            Op::Closure(3, 3, vec![]),
            Op::MakeVariant(4, LifecycleTag::Leaving as u16, vec![2, 1, 3]),
            Op::Return(4),
        ],
    );
    p.template.subs[0].sites[0]
        .modifiers
        .push(Modifier::Lifecycle(binding));
    p
}

#[test]
fn inert_fragment_holds_zero_then_unmounts_before_the_deadline_paint() -> Result<()> {
    let mut p = editor_package();
    p.template.styles.push(fade(150));
    // Before completion: WithLifecycle(Text("panel"), Leaving(7, ...)).
    // Afterwards replace it with an empty column, invalidating its identity.
    let binding = slot(
        &mut p,
        vec![
            Op::Int(1, 7),
            Op::Eq(2, 0, 1),
            Op::SwitchTag(2, vec![(1, 10)], Some(3)),
            Op::MakeVariant(2, MotionPreferenceTag::RespectSystem as u16, vec![]),
            Op::Closure(3, 3, vec![]),
            Op::MakeVariant(4, LifecycleTag::Leaving as u16, vec![1, 2, 3]),
            Op::Text(5, "panel".into()),
            Op::MakeVariant(6, ViewTag::Text as u16, vec![5]),
            Op::MakeVariant(7, ViewTag::WithLifecycle as u16, vec![6, 4]),
            Op::Return(7),
            Op::List(5, vec![], None),
            Op::MakeVariant(6, ViewTag::Column as u16, vec![5]),
            Op::Return(6),
        ],
    );
    p.template.subs[0].sites.push(Site {
        parent: Some(0),
        content: Content::Fragment {
            slot: binding,
            shape: FragmentShape::Node,
        },
        modifiers: vec![
            Modifier::Style(glui_bytecode::StyleSource::Static(1)),
            Modifier::Attr(AttrSource::Static {
                key: "inert".into(),
                value: "true".into(),
            }),
        ],
    });
    let mut a = app(p, 0)?;
    let id = a.scene.nodes[1].id;
    frame(&mut a, 0)?;
    assert_eq!(opacity(&a, id), 1.);
    for event in ["pointer_down", "click", "key_down"] {
        assert!(a.dispatch(id, event, "")?);
    }
    frame(&mut a, 75)?;
    assert_eq!(opacity(&a, id), 0.5);
    assert_eq!(a.model.int()?, 0);
    a.tick_clock(Duration::from_millis(75))?;
    let mut passes = 0;
    a.settle_frame(|a| {
        a.painter.prepare(&a.scene, a.size, 1.);
        if passes == 0 {
            assert_eq!(opacity(a, id), 0.);
        }
        passes += 1;
        Ok(())
    })?;
    assert_eq!(passes, 2);
    assert_eq!(a.model.int()?, 7);
    assert!(a.scene.node(id).is_none());
    assert!(a.painter.visible_rect(id).is_none());
    let mut list = PaintList::default();
    a.painter
        .paint_list(&a.scene, &mut list, a.size, 1., None, None, None);
    assert!(list.batches.iter().all(|b| b.node_id != Some(id)));
    assert!(!a.painter.animations.presentation.contains_key(&id));
    Ok(())
}

#[test]
fn immediate_and_reduced_exits_deliver_once_even_if_owner_stays() -> Result<()> {
    for (style, force, system, mid_exit) in [
        (Style::default(), false, false, false),
        (fade(0), false, false, false),
        (fade(150), true, false, false),
        (fade(150), false, true, false),
        (fade(150), false, false, true),
    ] {
        let has_exit = !style.declarations.is_empty();
        let mut a = app(bound(style, force), 0)?;
        if system {
            a.set_system_reduced_motion(true);
        }
        if mid_exit {
            frame(&mut a, 0)?;
            frame(&mut a, 75)?;
            assert_eq!(opacity(&a, 1), 0.5);
            a.set_system_reduced_motion(true);
        }
        frame(&mut a, 0)?;
        assert_eq!(a.model.int()?, 7);
        assert!(!a.has_finite_motion());
        if has_exit {
            assert_eq!(opacity(&a, 1), 0.);
        }
        a.update(Value::Int(20))?;
        frame(&mut a, 200)?;
        assert_eq!(a.model.int()?, 20);
    }
    Ok(())
}

#[test]
fn initial_shown_and_rapid_reopen_use_the_presented_value() -> Result<()> {
    // Positive odd models leave; zero and two are shown. Completion adds 10.
    let mut p = editor_package();
    p.template.styles[0] = fade(150);
    p.program.functions[3].code = vec![Op::Int(1, 10), Op::Add(2, 0, 1), Op::Return(2)];
    let binding = slot(
        &mut p,
        vec![
            Op::MakeVariant(1, MotionPreferenceTag::RespectSystem as u16, vec![]),
            Op::Int(2, 1),
            Op::Eq(3, 0, 2),
            Op::SwitchTag(3, vec![(1, 9)], Some(4)),
            Op::Int(2, 3),
            Op::Eq(3, 0, 2),
            Op::SwitchTag(3, vec![(1, 9)], Some(7)),
            Op::MakeVariant(4, LifecycleTag::Shown as u16, vec![0, 1]),
            Op::Return(4),
            Op::Closure(3, 3, vec![]),
            Op::MakeVariant(4, LifecycleTag::Leaving as u16, vec![0, 1, 3]),
            Op::Return(4),
        ],
    );
    p.template.subs[0].sites[0]
        .modifiers
        .push(Modifier::Lifecycle(binding));
    let mut a = app(p, 0)?;
    frame(&mut a, 0)?;
    assert!(!a.is_animating());
    assert_eq!(opacity(&a, 1), 1.);
    a.update(Value::Int(1))?;
    frame(&mut a, 0)?;
    frame(&mut a, 75)?;
    a.update(Value::Int(2))?;
    frame(&mut a, 0)?;
    assert_eq!(opacity(&a, 1), 0.5);
    frame(&mut a, 75)?;
    assert_eq!(opacity(&a, 1), 0.75);
    assert_eq!(a.model.int()?, 2);
    a.update(Value::Int(3))?;
    frame(&mut a, 0)?;
    assert_eq!(opacity(&a, 1), 0.75);
    frame(&mut a, 149)?;
    assert_eq!(a.model.int()?, 3);
    frame(&mut a, 1)?;
    assert_eq!(a.model.int()?, 13);
    assert_eq!(opacity(&a, 1), 0.);
    frame(&mut a, 150)?;
    assert_eq!(opacity(&a, 1), 1.);
    Ok(())
}

fn child(p: &mut Package, parent: usize, style: Style) -> usize {
    let index = p.template.subs[0].sites.len();
    let mut site = p.template.subs[0].sites[0].clone();
    site.modifiers.clear();
    site.parent = Some(parent);
    let Content::Element { style: id, .. } = &mut site.content else {
        unreachable!()
    };
    *id = p.template.styles.len();
    p.template.styles.push(style);
    p.template.subs[0].sites.push(site);
    index
}

fn set_scope(a: &mut App<Portable>, index: usize, generation: i64, leaving: bool) -> Result<()> {
    let callback = a.vm.call(2, &[&Value::Int(0)])?.field(1)?.clone();
    let node = &mut a.scene.nodes[index];
    node.attrs.set_lifecycle(NodeLifecycle {
        generation,
        leaving,
        force_reduced: false,
        on_complete: leaving.then_some(callback),
    });
    a.painter.mark_changed(node.id, false);
    Ok(())
}

#[test]
fn initial_generation_controls_descendant_enter() -> Result<()> {
    for generation in [0, 1] {
        let mut p = editor_package();
        child(&mut p, 0, fade(150));
        let mut a = app(p, 0)?;
        set_scope(&mut a, 0, generation, false)?;
        frame(&mut a, 0)?;
        assert_eq!(opacity(&a, 2), if generation == 0 { 1. } else { 0. });
        frame(&mut a, 75)?;
        assert_eq!(opacity(&a, 2), if generation == 0 { 1. } else { 0.5 });
    }
    Ok(())
}

#[test]
fn waits_for_panel_not_spinner_or_independent_scope() -> Result<()> {
    let mut p = bound(fade(120), false);
    let panel = child(&mut p, 0, fade(180));
    p.template.keyframes.push(KeyframeClip {
        initial: vec![V::Rotate(0)],
        steps: vec![KeyframeStep {
            timing: tween(600),
            values: vec![V::Rotate(360)],
        }],
    });
    let mut spinner = Style::default();
    spinner.push(
        Default::default(),
        StyleValue::Animation(ClipRef::Static(0), PlaybackSpec::DecorativeLoop),
    );
    child(&mut p, panel, spinner);
    let nested = child(&mut p, panel, fade(300));
    let mut a = app(p, 0)?;
    set_scope(&mut a, nested, 9, true)?;
    frame(&mut a, 0)?;
    frame(&mut a, 120)?;
    assert_eq!(opacity(&a, 1), 0.);
    assert_eq!(a.model.int()?, 0);
    frame(&mut a, 60)?;
    assert_eq!(a.model.int()?, 7);
    assert_eq!(opacity(&a, 2), 0.);
    frame(&mut a, 120)?;
    assert_eq!(a.model.int()?, 9);
    assert!(a.is_animating() && !a.has_finite_motion());
    Ok(())
}

#[test]
fn sorted_by_deadline_depth_and_scene_order_and_stale_tickets_are_dropped() -> Result<()> {
    let mut p = bound(fade(150), false);
    for ms in [150, 150, 100] {
        child(&mut p, 0, fade(ms));
    }
    let mut a = app(p, 0)?;
    for i in 1..4 {
        set_scope(&mut a, i, i as i64, true)?;
    }
    frame(&mut a, 0)?;
    a.tick_clock(Duration::from_millis(200))?;
    a.painter.advance(a.clock.resolve_at_frame_time());
    let ready = a.painter.animations.finish(&a.scene);
    assert_eq!(
        ready
            .iter()
            .map(|c| c.ticket.generation)
            .collect::<Vec<_>>(),
        [3, 1, 2, 7]
    );
    a.scene.nodes.pop();
    a.scene.reindex();
    a.dispatch_lifecycle_completion(ready[0])?;
    assert_eq!(a.model.int()?, 0);
    set_scope(&mut a, 1, 4, true)?;
    a.dispatch_lifecycle_completion(ready[1])?;
    assert_eq!(a.model.int()?, 0);
    a.reload(bound(fade(150), false))?;
    let mut stale = ready[3];
    stale.ticket.owner = a.scene.nodes[0].id;
    a.dispatch_lifecycle_completion(stale)?;
    assert_eq!(a.model.text()?, "unsaved");
    assert!(a.painter.animations.lifecycle.pending.is_empty());
    Ok(())
}

#[test]
fn bounded_settle_defers_the_last_generation_without_flashing() -> Result<()> {
    let mut p = editor_package();
    p.template.styles[0] = fade(0);
    let mut a = app(p, 0)?;
    let frozen = a.clock.resolve_at_frame_time();
    let mut passes = 0;
    a.settle_frame(|a| {
        passes += 1;
        assert_eq!(a.clock.resolve_at_frame_time(), frozen);
        set_scope(a, 0, passes, true)?;
        a.painter.prepare(&a.scene, a.size, 1.);
        Ok(())
    })?;
    assert_eq!(passes, crate::app::animation::MAX_SETTLE_PASSES as i64);
    assert_eq!(a.model.int()?, passes - 1);
    assert!(a.is_animating());
    assert_eq!(opacity(&a, 1), 0.);
    frame(&mut a, 0)?;
    assert_eq!(a.model.int()?, passes);
    assert!(!a.is_animating());
    Ok(())
}
