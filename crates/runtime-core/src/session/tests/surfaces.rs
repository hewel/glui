use super::*;
use crate::app::input::surface_fixture::{Probe, surface_package};
use glui_bytecode::{BitKind, BitSegment, BitSize, BitSpec, Endian, abi::ViewTag};
use glui_vm::Value;
use std::time::Duration;

fn stage(p: Package, probe: &Probe) -> Result<Session> {
    Session::stage_with_surfaces(p, VIEW, probe.catalog())
}
#[test]
fn duplicate_permissions_cannot_mask_a_change_of_authority() -> Result<()> {
    for reload in [false, true] {
        for changed in [false, true] {
            let probe = Probe::default();
            probe.0.lock().unwrap().version = Some(1);
            let mut p = surface_package();
            p.program.model_schema = "same".into();
            p.permissions.push("host".into());
            let mut s = stage(p.clone(), &probe)?;
            s.activate()?;
            s.drain_actions();
            p.permissions.pop();
            p.permissions.reverse();
            if changed {
                p.permissions.push("filesystem".into());
            }
            if reload {
                s.app.reload(p)?;
            } else {
                s.replace(stage(p, &probe)?, true)?;
            }
            assert_eq!(
                probe.0.lock().unwrap().restored,
                [None, (!changed).then(String::new)]
            );
        }
    }
    Ok(())
}

#[test]
fn retained_keyed_rows_move_with_their_live_frames() -> Result<()> {
    use glui_bytecode::{SlotInput, SubTemplate, abi::TUPLE};
    let probe = Probe::default();
    let mut p = surface_package();
    let mut row = p.template.subs[0].sites.pop().unwrap();
    row.parent = None;
    row.content = Content::Fragment {
        slot: 1,
        shape: glui_bytecode::FragmentShape::Node,
    };
    p.template.subs[0].sites.push(glui_bytecode::Site {
        parent: Some(0),
        content: Content::Keyed { list: 0, row: 1 },
        modifiers: vec![],
    });
    p.template.subs.push(SubTemplate {
        params: 1,
        sites: vec![row],
    });
    p.program.slots[0].function = 3;
    p.program.slots.push(Slot {
        function: 4,
        reads: Some(vec![]),
        owner: 1,
        inputs: vec![SlotInput::Param { owner: 1, index: 0 }],
        kind: SlotKind::Binding,
    });
    p.program.functions[4].arity = 2;
    p.program.functions[4].code.insert(0, Op::Move(0, 1));
    let rows = |keys: [&str; 2]| {
        let values = Value::sequence(keys.into_iter().map(Value::string).collect()).unwrap();
        Value::variant(TUPLE, vec![values.clone(), values]).unwrap()
    };
    let mut app = App::new(
        p,
        Some(rows(["a", "b"])),
        1,
        Effects::with_backend(Portable {
            catalog: probe.catalog(),
            ..Default::default()
        }),
        "main",
        None,
    )?;
    let prepare = |app: &mut App<Portable>| {
        app.painter.prepare(&app.scene, VIEW.size, 1.);
        app.prepare_surfaces(Instant::now());
    };
    prepare(&mut app);
    let a = app.surface_status("panel", "a").unwrap();
    let id = app.scene.nodes[2].id;
    app.update(rows(["b", "a"]))?;
    prepare(&mut app);
    assert_eq!(app.scene.nodes[3].id, id);
    let after = app.surface_status("panel", "a").unwrap();
    assert_eq!(
        (after.generation, after.revision),
        (a.generation, a.revision)
    );
    let state = probe.0.lock().unwrap();
    assert_eq!(
        (state.ports.len(), state.prepares, state.unmounts),
        (2, 2, 0)
    );
    Ok(())
}

#[test]
fn surface_channels_are_bound_to_the_active_window_generation() -> Result<()> {
    let probe = Probe::default();
    let mut p = surface_package();
    p.program.subscriptions = Some(2);
    p.program.functions[2].code = vec![
        Op::Text(0, "unsaved".into()),
        Op::Text(1, "surface:panel".into()),
        Op::BitArray(2, vec![]),
        Op::Closure(3, 3, vec![]),
        Op::MakeVariant(
            0,
            glui_bytecode::abi::Subscription::Host as u16,
            vec![0, 1, 2, 3],
        ),
        Op::Return(0),
    ];
    let mut s = stage(p, &probe)?;
    s.activate()?;
    let old = probe.0.lock().unwrap().ports[0].clone();
    old.emit(vec![7]).unwrap();
    s.app.update(Value::string("away"))?;
    s.app.update(Value::string("unsaved"))?;
    let current = probe.0.lock().unwrap().ports[2].clone();
    assert!(old.emit(vec![8]).is_err());
    current.emit(vec![9]).unwrap();
    s.app.effects.set_host_policy(Some(Default::default()));
    assert!(current.emit(vec![10]).is_err());
    assert_eq!(probe.0.lock().unwrap().unmounts, 3);
    Ok(())
}

#[test]
fn admission_is_atomic_and_ports_do_not_outlive_a_generation() -> Result<()> {
    let probe = Probe::default();
    let mut p = surface_package();
    p.permissions.clear();
    assert!(stage(p, &probe).is_err());
    let mut p = surface_package();
    p.program.functions[4].code.splice(
        1..2,
        [
            Op::Int(2, 0),
            Op::BitArray(
                2,
                vec![BitSegment {
                    value: 2,
                    spec: BitSpec {
                        kind: BitKind::Int,
                        size: BitSize::Fixed(1),
                        endian: Endian::Big,
                        signed: false,
                    },
                }],
            ),
        ],
    );
    assert!(stage(p, &probe).is_err());
    let mut p = surface_package();
    let mut second = p.template.subs[0].sites[1].clone();
    if let Content::Fragment { slot, .. } = &mut second.content {
        *slot = 1
    }
    p.template.subs[0].sites.push(second);
    let mut slot = p.program.slots[0].clone();
    slot.function = 5;
    slot.reads = Some(vec![]);
    p.program.slots.push(slot);
    let mut fixed = p.program.functions[4].clone();
    fixed.name = "fixed".into();
    fixed.code.insert(0, Op::Text(0, "fixed".into()));
    p.program.functions.push(fixed);
    let mut s = stage(p.clone(), &probe)?;
    assert!(probe.0.lock().unwrap().ports.is_empty());
    s.activate()?;
    let mounts = || probe.0.lock().unwrap().ports.len();
    assert_eq!(mounts(), 2);
    let first = s.surface_status("panel", "unsaved").unwrap().generation;
    let revision = s.app.scene_revision;
    assert!(
        s.app
            .update(Value::string("fixed"))
            .unwrap_err()
            .to_string()
            .contains("duplicate surface")
    );
    assert_eq!(s.app.scene_revision, revision);
    assert_eq!(s.app.model.text()?, "unsaved");
    assert_eq!(probe.0.lock().unwrap().unmounts, 0);
    s.app.enable_tools();
    s.app.update(Value::string("other"))?;
    assert_eq!(probe.0.lock().unwrap().unmounts, 1);
    s.app.rewind(1)?;
    s.prepare_frame()?;
    s.app.resume_live()?;
    assert_eq!(mounts(), 3);
    s.app.update(Value::string("unsaved"))?;
    assert!(s.surface_status("panel", "unsaved").unwrap().generation > first);
    s.app.reload(p)?;
    assert_eq!(mounts(), 6);
    assert_eq!(probe.0.lock().unwrap().unmounts, 4);
    s.app.effects.revoke_host("panel");
    s.app.effects.revoke_host("panel");
    drop(s);
    assert_eq!(probe.0.lock().unwrap().unmounts, 6);
    Ok(())
}
#[test]
fn reparent_and_reorder_preserve_mounts_and_validate_before_mutation() -> Result<()> {
    let probe = Probe::default();
    let mut p = surface_package();
    p.program.functions[4].code = vec![Op::Return(0)];
    let panel = |key: &str, props: Vec<u8>| {
        Value::variant(
            ViewTag::Surface as u16,
            vec![
                Value::string("panel"),
                Value::string(key),
                Value::bit_array(props),
            ],
        )
        .unwrap()
    };
    let row = |children| {
        Value::variant(
            ViewTag::Row as u16,
            vec![Value::sequence(children).unwrap()],
        )
        .unwrap()
    };
    let mut app = App::new(
        p,
        Some(row(vec![panel("a", vec![]), panel("b", vec![])])),
        1,
        Effects::with_backend(Portable {
            catalog: probe.catalog(),
            ..Default::default()
        }),
        "main",
        None,
    )?;
    let generation = app.surface_status("panel", "a").unwrap().generation;
    app.update(row(vec![
        panel("b", vec![]),
        row(vec![panel("a", vec![1])]),
    ]))?;
    assert_eq!(
        app.surface_status("panel", "a").unwrap().generation,
        generation
    );
    assert!(
        app.update(row(vec![panel("a", vec![2]), panel("c", vec![255])]))
            .is_err()
    );
    assert!(
        app.update(panel("a", vec![0; glui_vm::JSON_BYTE_LIMIT + 1]))
            .is_err()
    );
    app.update(panel("a", vec![1]))?;
    let state = probe.0.lock().unwrap();
    assert_eq!(state.ports.len(), 2);
    assert_eq!(state.updates, 1);
    assert_eq!(state.unmounts, 1);
    Ok(())
}
#[test]
fn scrolled_and_zero_size_surfaces_suspend_without_resizing_on_placement() -> Result<()> {
    let probe = Probe::default();
    let mut p = surface_package();
    for (name, n) in [("overflow", 2), ("start", 0)] {
        p.template.styles[0]
            .property(Default::default(), name, [n, 0, 0, 0])
            .unwrap();
    }
    let mut spacer = p.template.subs[0].sites[0].clone();
    spacer.parent = Some(0);
    if let Content::Element { style, .. } = &mut spacer.content {
        *style = 1
    }
    p.template.subs[0].sites.push(spacer);
    let mut s = Session::stage_with_surfaces(
        p,
        Viewport {
            size: (96, 40),
            scale: 1.,
        },
        probe.catalog(),
    )?;
    s.activate()?;
    s.prepare_frame()?;
    let root = s.app.scene.nodes[0].id;
    for (y, visible, prepares) in [(12, true, 1), (52, false, 1), (0, true, 2)] {
        assert!(s.app.painter.scroll_to(root, 0, y));
        s.app.prepare_surfaces(Instant::now());
        let state = probe.0.lock().unwrap();
        let g = state.geometry.last().unwrap();
        assert_eq!(g.visible, visible);
        assert_eq!(g.size_epoch, 1);
        assert_eq!(state.prepares, prepares);
    }
    let mut p = surface_package();
    p.template.styles[1]
        .property(Default::default(), "height", [0; 4])
        .unwrap();
    let mut zero = stage(p, &probe)?;
    zero.activate()?;
    zero.prepare_frame()?;
    assert!(!zero.surface_status("panel", "unsaved").unwrap().visible);
    assert_eq!(probe.0.lock().unwrap().prepares, 2);
    Ok(())
}
#[test]
fn visual_wakes_replay_and_visibility_are_independent_of_update() -> Result<()> {
    use anyrender::ImageRenderer;
    let probe = Probe::default();
    let mut s = stage(surface_package(), &probe)?;
    s.activate()?;
    s.drain_actions();
    let port = probe.0.lock().unwrap().ports[0].clone();
    let model_revision = s.app.scene_revision;
    probe.0.lock().unwrap().invalidate_during_prepare = true;
    let mut renderer = anyrender_vello_cpu::VelloCpuImageRenderer::new(VIEW.size.0, VIEW.size.1);
    let render = |renderer: &mut anyrender_vello_cpu::VelloCpuImageRenderer,
                  frame: &PreparedFrame<'_>| {
        let mut direct = vec![];
        let mut recorded = vec![];
        let mut list = PaintList::default();
        frame.record_into(&mut list);
        assert_eq!(list.census().images, 1);
        renderer.reset();
        renderer.render_to_vec(|target| frame.paint_into(target), &mut direct);
        renderer.reset();
        renderer.render_to_vec(|target| list.lower_to(target), &mut recorded);
        assert!(direct == recorded);
        direct
    };
    let first = render(&mut renderer, &s.prepare_frame()?);
    assert_eq!(probe.0.lock().unwrap().prepares, 1);
    assert!(s.wake_plan(Instant::now()).redraw);
    port.invalidate();
    port.invalidate();
    let second = render(&mut renderer, &s.prepare_frame()?);
    assert!(first != second);
    assert!(render(&mut renderer, &s.prepare_frame()?) == second);
    assert_eq!(probe.0.lock().unwrap().prepares, 2);
    let at = Instant::now() + Duration::from_secs(5);
    port.request_frame_at(at);
    port.request_frame_at(at + Duration::from_secs(1));
    assert_eq!(s.wake_plan(Instant::now()).deadline, Some(at));
    s.app.prepare_surfaces(at);
    assert_eq!(probe.0.lock().unwrap().prepares, 3);
    s.set_occluded(true);
    port.invalidate();
    port.request_frame_at(at);
    s.prepare_frame()?;
    assert!(s.wake_plan(Instant::now()).deadline.is_none());
    assert_eq!(probe.0.lock().unwrap().prepares, 3);
    s.set_occluded(false);
    s.prepare_frame()?;
    assert_eq!(probe.0.lock().unwrap().prepares, 4);
    s.set_viewport(Viewport { scale: 1., ..VIEW })?;
    s.prepare_frame()?;
    let status = s.surface_status("panel", "unsaved").unwrap();
    assert_eq!(status.size_epoch, 2);
    assert_eq!(status.revision, Some(5));
    assert_eq!(s.app.scene_revision, model_revision);
    assert!(!s.wake_plan(Instant::now()).wants_frame);
    Ok(())
}
