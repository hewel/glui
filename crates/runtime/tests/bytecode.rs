use glui_bytecode::{Function, Op, Package, Program, Template, Window};
use glui_vm::Vm;

#[path = "../../test_seed.rs"]
mod test_seed;
use test_seed::Seed;

fn fixture() -> Package {
    Package {
        namespace: "examples.mutation".into(),
        window: Window {
            title: "稽核".into(),
            width: 400,
            height: 200,
        },
        template: Template {
            keyframes: vec![],
            subs: vec![Default::default()],
            styles: vec![],
        },
        assets: [("image.png".into(), (0..=255).collect())].into(),
        permissions: vec!["network".into()],
        symbols: Default::default(),
        program: Program {
            init: 0,
            update: 1,
            effects: false,
            subscriptions: None,
            slots: vec![],
            model_schema: "Int".into(),
            functions: vec![
                Function {
                    name: "init".into(),
                    arity: 0,
                    registers: 2,
                    locations: vec![],
                    code: vec![
                        Op::Int(0, 123),
                        Op::Int(1, 456),
                        Op::Add(0, 0, 1),
                        Op::Return(0),
                    ],
                },
                Function {
                    name: "update".into(),
                    arity: 2,
                    registers: 2,
                    locations: vec![],
                    code: vec![Op::Return(0)],
                },
            ],
        },
    }
}

#[test]
fn public_host_registry_delivers_worker_results_across_restarts() -> anyhow::Result<()> {
    use glui::{HostCancellation, HostError, HostRegistry};
    use glui_bytecode::{Content, Kind, Site, Slot, Style};
    use std::sync::mpsc;

    let mut package = fixture();
    package.template.styles.push(Style::default());
    for (kind, parent, binding) in [(Kind::Column, None, None), (Kind::Text, Some(0), Some(0))] {
        package.template.subs[0].sites.push(Site {
            parent,
            content: Content::Element {
                kind,
                style: 0,
                text: String::new(),
                placeholder: String::new(),
                binding,
                click: None,
                input: None,
            },
            modifiers: vec![],
        });
    }
    let program = &mut package.program;
    program.effects = true;
    program.slots.push(Slot {
        function: 2,
        reads: None,
        owner: 0,
        inputs: vec![],
        kind: glui_bytecode::SlotKind::Binding,
    });
    program.functions.push(Function {
        name: "identity".into(),
        arity: 1,
        registers: 1,
        locations: vec![],
        code: vec![Op::Return(0)],
    });
    program.functions[0].registers = 5;
    program.functions[0].code = vec![
        Op::Text(0, "pending".into()),
        Op::Text(1, "demo".into()),
        Op::Text(2, "echo".into()),
        Op::Text(3, "hello".into()),
        Op::Closure(4, 2, vec![]),
        Op::MakeVariant(1, 31, vec![1, 2, 3, 4]),
        Op::MakeVariant(0, 0, vec![0, 1]),
        Op::Return(0),
    ];
    // Render the actual Ok payload or the two expected error constructors.
    program.functions[1].code = vec![
        Op::Field(0, 1, 0),
        Op::SwitchTag(1, vec![(0, 6)], Some(2)),
        Op::SwitchTag(0, vec![(0, 3), (2, 5)], None),
        Op::Text(0, "missing".into()),
        Op::Jump(6),
        Op::Text(0, "denied".into()),
        Op::MakeVariant(1, 0, vec![]),
        Op::MakeVariant(0, 0, vec![0, 1]),
        Op::Return(0),
    ];

    let root = tempfile::tempdir()?;
    let file = root.path().join("app.glui");
    let scenario = root.path().join("app.smoke");
    let (tx, rx) = mpsc::channel();
    let mut registry = HostRegistry::default();
    registry.register(
        "demo",
        "echo",
        move |text, cancel: &HostCancellation| -> Result<_, HostError> {
            assert!(!cancel.cancelled());
            tx.send(std::thread::current().id()).unwrap();
            Ok(format!("reply:{text}"))
        },
    );
    for (granted, hosts, expected) in [
        (false, registry.clone(), "denied"),
        (true, HostRegistry::default(), "missing"),
        (true, registry, "reply:hello"),
    ] {
        package.permissions = if granted { vec!["host".into()] } else { vec![] };
        std::fs::write(&file, package.encode().unwrap())?;
        std::fs::write(
            &scenario,
            format!("wait {expected}\nrestart\nwait {expected}\n"),
        )?;
        glui::smoke(&file, &scenario, hosts)?;
    }
    let calls: Vec<_> = rx.try_iter().collect();
    assert_eq!(calls.len(), 2);
    assert!(calls.iter().all(|id| *id != std::thread::current().id()));
    Ok(())
}

#[test]
fn v8_children_evaluate_derived_and_binding_slots() {
    use glui_bytecode::{
        Content, FragmentShape, Kind, Modifier, Site, Slot, SlotKind, StyleSource,
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("future.glui");
    let run = |package: &Package, mode: &str| {
        std::fs::write(&path, package.encode().unwrap()).unwrap();
        std::process::Command::new(env!("CARGO_BIN_EXE_glui"))
            .arg(&path)
            .arg(mode)
            .output()
            .unwrap()
    };
    let traps = |package: &Package| {
        let result = run(package, "--smoke");
        assert!(!result.status.success());
        assert!(String::from_utf8_lossy(&result.stderr).contains("unexpected evaluation"));
    };
    let mut package = fixture();
    package.template.styles.push(Default::default());
    package.template.subs[0].sites.push(Site {
        parent: None,
        content: Content::Element {
            kind: Kind::Column,
            style: 0,
            text: String::new(),
            placeholder: String::new(),
            binding: None,
            click: None,
            input: None,
        },
        modifiers: vec![Modifier::Style(StyleSource::Static(0))],
    });
    assert!(run(&package, "--smoke").status.success());
    package.program.functions.push(Function {
        name: "trap".into(),
        arity: 1,
        registers: 1,
        locations: vec![],
        code: vec![Op::Panic("unexpected evaluation".into())],
    });
    package.program.slots.push(Slot {
        function: 2,
        reads: None,
        owner: 0,
        inputs: vec![],
        kind: SlotKind::Derived,
    });
    package.program.slots.push(Slot {
        function: 1,
        reads: Some(vec![]),
        owner: 0,
        inputs: vec![glui_bytecode::SlotInput::Derived(0)],
        kind: SlotKind::Binding,
    });
    package.template.subs[0].sites.push(Site {
        parent: Some(0),
        modifiers: vec![],
        content: Content::Fragment {
            slot: 1,
            shape: FragmentShape::Children,
        },
    });
    let dump = String::from_utf8(run(&package, "--dump").stdout).unwrap();
    for expected in [
        "GLUI v8:",
        "1 bindings, 1 derived",
        "modifiers: [Style(Static(0))]",
        "Fragment(children, 1)",
        "inputs=[Derived(0)]",
    ] {
        assert!(dump.contains(expected), "{dump}");
    }
    assert!(!dump.contains("constant"));
    let diagnostics = run(&package, "--diagnostics");
    let json: serde_json::Value = serde_json::from_slice(&diagnostics.stdout).unwrap();
    assert_eq!(json["format"], 6);
    traps(&package);
    let modifiers = &mut package.template.subs[0].sites[0].modifiers;
    modifiers.clear();
    package.template.subs[0].sites.pop();
    package.program.slots.pop();
    traps(&package);
    package.program.slots[0].kind = SlotKind::Binding;
    package.template.subs[0].sites.push(Site {
        parent: Some(0),
        modifiers: vec![],
        content: Content::Fragment {
            slot: 0,
            shape: FragmentShape::Children,
        },
    });
    traps(&package);
    package.template.subs[0].sites.pop();
    let modifiers = &mut package.template.subs[0].sites[0].modifiers;
    modifiers.push(Modifier::Style(StyleSource::Dynamic(0)));
    traps(&package);
}

#[test]
fn v8_stages_valid_scopes_and_rejects_invalid_graphs_before_init() {
    use glui_bytecode::{
        Content, FragmentShape::Node, Site, Slot, SlotInput, SlotKind, SubTemplate,
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("scopes.glui");
    let run = |mode: &str| {
        std::process::Command::new(env!("CARGO_BIN_EXE_glui"))
            .arg(&path)
            .arg(mode)
            .output()
            .unwrap()
    };
    let mut package = fixture();
    package.program.functions[0].code = vec![Op::Panic("init executed".into())];
    package.program.functions.push(Function {
        name: "identity".into(),
        arity: 1,
        registers: 1,
        locations: vec![],
        code: vec![Op::Return(0)],
    });
    package.template.styles.push(Default::default());
    let binding = Slot {
        owner: 0,
        function: 2,
        reads: None,
        inputs: vec![],
        kind: SlotKind::Binding,
    };
    package.program.slots.push(binding.clone());
    let site = |content| Site {
        parent: None,
        content,
        modifiers: vec![],
    };
    let check = |package: &Package, expected: &[&str]| {
        std::fs::write(&path, package.encode().unwrap()).unwrap();
        let result = run("--diagnostics");
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let json: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(json["format"], 6);
        let dump = String::from_utf8(run("--dump").stdout).unwrap();
        for part in expected {
            assert!(dump.contains(part), "{dump}");
        }
        let result = run("--smoke");
        let error = String::from_utf8_lossy(&result.stderr);
        assert!(
            !result.status.success() && error.contains("init executed"),
            "{error}"
        );
    };
    package.template.subs[0].sites.push(site(Content::Branch {
        selector: 0,
        shape: Node,
        arms: vec![1],
    }));
    package.template.subs.push(SubTemplate {
        params: 0,
        sites: vec![site(Content::Fragment {
            slot: 1,
            shape: Node,
        })],
    });
    package.program.slots.push(Slot {
        owner: 1,
        ..binding
    });
    let mut children = package.clone();
    let sites = &mut children.template.subs[0].sites;
    sites[0].parent = Some(0);
    if let Content::Branch { shape, .. } = &mut sites[0].content {
        *shape = glui_bytecode::FragmentShape::Children;
    }
    sites.insert(
        0,
        site(Content::Element {
            kind: glui_bytecode::Kind::Column,
            style: 0,
            text: String::new(),
            placeholder: String::new(),
            binding: None,
            click: None,
            input: None,
        }),
    );
    check(&children, &["Branch", "Children"]);
    package.template.subs[0].sites[0] = site(Content::Keyed { list: 0, row: 1 });
    package.template.subs[1].params = 1;
    check(&package, &["Keyed", "sub 1: params=1"]);
    package.program.slots[1].function = 1;
    package.program.slots[1]
        .inputs
        .push(SlotInput::Param { owner: 1, index: 0 });
    check(&package, &["Param { owner: 1, index: 0 }"]);
    package.template.subs[1].params = 0;
    std::fs::write(&path, package.encode().unwrap()).unwrap();
    let result = run("--smoke");
    let error = String::from_utf8_lossy(&result.stderr);
    assert!(
        !result.status.success()
            && error.contains("keyed row requires one parameter")
            && !error.contains("init executed"),
        "{error}"
    );
    package.template.subs[1].params = 1;

    package.template.subs[0].sites[0] = site(Content::Keyed { list: 0, row: 0 });
    std::fs::write(&path, package.encode().unwrap()).unwrap();
    assert!(run("--dump").status.success());
    for mode in ["--diagnostics", "--smoke"] {
        let result = run(mode);
        let error = String::from_utf8_lossy(&result.stderr);
        assert!(
            !result.status.success() && error.contains("invalid subtemplate reference"),
            "{error}"
        );
    }
}

#[test]
fn dynamic_corner_shape_updates_click_target_and_recorded_pixels() -> anyhow::Result<()> {
    use anyrender::ImageRenderer;
    use anyrender_vello_cpu::VelloCpuImageRenderer;
    use glui_bytecode::{
        Content, Kind, Modifier, Site, Slot, SlotKind, Style, StyleRule, StyleSource, Utility,
    };
    use glui_runtime_core::{
        ElementState, InputEvent, MouseButton, PaintList, PointerKind, Session, Viewport,
    };

    let mut package = fixture();
    let program = &mut package.program;
    program.functions[0].code = vec![Op::Int(0, 0), Op::Return(0)];
    program.functions[1].code = vec![Op::Int(1, 1), Op::Sub(0, 1, 0), Op::Return(0)];
    for (name, code) in [
        ("click", vec![Op::Return(0)]),
        (
            "corners",
            vec![
                Op::Text(1, "corner_shape".into()),
                Op::Int(2, 0),
                Op::MakeVariant(3, Utility::Property as u16, vec![1, 0, 2, 2, 2]),
                Op::List(3, vec![3], None),
                Op::Return(3),
            ],
        ),
    ] {
        program.slots.push(Slot {
            function: program.functions.len().try_into()?,
            kind: SlotKind::Binding,
            owner: 0,
            inputs: vec![],
            reads: None,
        });
        program.functions.push(Function {
            name: name.into(),
            arity: 1,
            registers: 4,
            locations: vec![],
            code,
        });
    }
    // The dynamic round declaration must override a static continuous base.
    let mut style = Style::default();
    for (name, value) in [
        ("width", 100),
        ("height", 100),
        ("background", 0),
        ("radius", 24),
        ("corner_shape", 1),
    ] {
        style
            .property(StyleRule::default(), name, [value, 0, 0, 0])
            .unwrap();
    }
    package.template.styles = vec![Style::default(), style];
    for (kind, style, parent, click, modifiers) in [
        (Kind::Column, 0, None, None, vec![]),
        (
            Kind::Button,
            1,
            Some(0),
            Some(0),
            vec![Modifier::Style(StyleSource::Dynamic(1))],
        ),
    ] {
        package.template.subs[0].sites.push(Site {
            parent,
            content: Content::Element {
                kind,
                style,
                text: String::new(),
                placeholder: String::new(),
                binding: None,
                click,
                input: None,
            },
            modifiers,
        });
    }
    let view = Viewport {
        size: (100, 100),
        scale: 1.,
    };
    let package = Package::decode(&package.encode()?).map_err(anyhow::Error::msg)?;
    let mut session = Session::new(package, view)?;
    let mut list = PaintList::default();
    let mut renderer = VelloCpuImageRenderer::new(100, 100);
    let mut pixels = Vec::new();
    let mut shoulder = |session: &mut Session| -> anyhow::Result<_> {
        session.prepare_frame()?.record_into(&mut list);
        renderer.reset();
        renderer.render_to_vec(|scene| list.lower_to(scene), &mut pixels);
        Ok(<[u8; 64]>::try_from(&pixels[16 * 4..32 * 4])?)
    };
    let click = |session: &mut Session, position: kurbo::Point| -> anyhow::Result<()> {
        for state in [ElementState::Pressed, ElementState::Released] {
            session.handle(InputEvent::PointerButton {
                position,
                kind: PointerKind::Mouse,
                button: MouseButton::Left,
                state,
            })?;
        }
        Ok(())
    };

    let round = shoulder(&mut session)?;
    // Just inside the circular tangent, but outside the continuous shoulder.
    let tangent = kurbo::Point::new(24., 0.1);
    click(&mut session, tangent)?;
    assert_eq!(session.inspect()["model"], "1");
    let continuous = shoulder(&mut session)?;
    assert_ne!(round, continuous);
    click(&mut session, tangent)?;
    assert_eq!(session.inspect()["model"], "1");
    click(&mut session, kurbo::Point::new(50., 50.))?;
    assert_eq!(session.inspect()["model"], "0");
    assert_eq!(shoulder(&mut session)?, round);
    Ok(())
}

#[test]
fn native_snapshot_matches_pixel_geometry_after_resize() {
    use glui_bytecode::{Content, Kind, Site, Style, StyleRule};
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let mut package = fixture();
    for (parent, declarations) in [
        (
            None,
            &[("background", 0x102030), ("start", 0), ("cross", 1)][..],
        ),
        (
            Some(0),
            &[("width", 24), ("height", 16), ("background", 0x80c0ff)][..],
        ),
    ] {
        let mut style = Style::default();
        for &(name, value) in declarations {
            style
                .property(StyleRule::default(), name, [value, 0, 0, 0])
                .unwrap();
        }
        package.template.subs[0].sites.push(Site {
            parent,
            content: Content::Element {
                kind: Kind::Column,
                style: package.template.styles.len(),
                text: String::new(),
                placeholder: String::new(),
                binding: None,
                click: None,
                input: None,
            },
            modifiers: vec![],
        });
        package.template.styles.push(style);
    }
    std::fs::write(root.join("geometry.glui"), package.encode().unwrap()).unwrap();
    std::fs::write(
        root.join("geometry.smoke"),
        "frame 64x32\nsnapshot actual.png\nmatches expected.png\n",
    )
    .unwrap();
    let expected = image::RgbaImage::from_fn(64, 32, |x, y| {
        if x < 24 && y < 16 {
            image::Rgba([128, 192, 255, 255])
        } else {
            image::Rgba([16, 32, 48, 255])
        }
    });
    expected.save(root.join("expected.png")).unwrap();
    let result = std::process::Command::new(env!("CARGO_BIN_EXE_glui"))
        .current_dir(root)
        .args(["geometry.glui", "--smoke", "geometry.smoke"])
        .output()
        .unwrap();
    let actual = image::open(root.join("actual.png")).unwrap().into_rgba8();
    let first = actual
        .enumerate_pixels()
        .find(|(x, y, c)| expected.get_pixel(*x, *y) != *c);
    assert!(
        result.status.success(),
        "first difference: {first:?}; {}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(actual, expected);
}

#[test]
fn rejects_truncations_and_bit_flips_in_code_metadata_and_resources() {
    let mut data = fixture().encode().unwrap();
    let decoded = Package::decode(&data).unwrap();
    assert_eq!(decoded.assets["image.png"][254], 254);
    for i in 0..data.len() {
        assert!(Package::decode(&data[..i]).is_err(), "accepted prefix {i}");
        for bit in 0..8 {
            data[i] ^= 1 << bit;
            assert!(
                Package::decode(&data).is_err(),
                "accepted damaged byte {i}, bit {bit}"
            );
            data[i] ^= 1 << bit;
        }
    }
}

#[test]
fn fuzz_package_payloads_and_verification_limits() {
    let mut seed = Seed(0x79cb_25ad);
    let mut package = fixture();
    package.assets.clear();
    let original = package.encode().unwrap();
    let start = glui_bytecode::HEADER.len() + 4;
    for i in 0..768 {
        let mut bytes = original.clone();
        let at = start + seed.below(bytes.len() - start);
        match i % 6 {
            0 => {
                bytes.resize(seed.below(512), 0);
                bytes.iter_mut().for_each(|b| *b = seed.below(256) as u8);
            }
            1 => bytes.truncate(at),
            2 => bytes[at] ^= 1 << seed.below(8),
            3 => {
                // A bincode varint length of u64::MAX.
                bytes.splice(at..=at, [253, 255, 255, 255, 255, 255, 255, 255, 255]);
            }
            _ => {
                let op = match seed.below(4) {
                    0 => Op::Jump(u16::MAX),
                    1 => Op::SwitchTag(0, vec![(1, 3), (1, 2)], None),
                    2 => Op::Closure(0, u16::MAX, vec![1]),
                    _ => Op::Return(2 + seed.below(60000) as u16),
                };
                package.program.functions[0].code[2] = op;
                bytes = package.encode().unwrap();
            }
        }
        // Exercise the payload reader rather than stopping at the checksum.
        #[cfg(feature = "gpu")]
        if i % 6 != 0 {
            let crc = crc32fast::hash(&bytes[start..]).to_le_bytes();
            bytes[glui_bytecode::HEADER.len()..start].copy_from_slice(&crc);
        }
        let result = Package::decode(&bytes).map(|p| Vm::new(p.program));
        if i % 6 >= 4 {
            assert!(result.unwrap().is_err(), "case {i}");
        }
    }

    // Each back edge intersects a different register mask with the entry mask.
    let init = &mut package.program.functions[0];
    init.registers = u16::MAX;
    init.code = vec![
        Op::Bool(0, true),
        Op::SwitchTag(0, (0..32000).map(|tag| (tag, 0)).collect(), None),
    ];
    let decoded = Package::decode(&package.encode().unwrap()).unwrap();
    let error = Vm::new(decoded.program).err().unwrap();
    assert!(format!("{error:#}").contains("verification budget exceeded"));
}

#[test]
fn fuzz_decoded_register_operands_against_integer_semantics() {
    // Send well-formed, checksummed programs through the real decoder and
    // verifier; compare accepted arithmetic to a separate two-register oracle.
    let mut package = fixture();
    let mut seed = Seed(0x38d5_1131);
    let mut register = || {
        let state = seed.next();
        if state & 7 == 7 {
            (state >> 16) as u16
        } else {
            (state & 1) as u16
        }
    };
    for _ in 0..1000 {
        let (dst, a, b, out) = (register(), register(), register(), register());
        let code = &mut package.program.functions[0].code;
        code[2] = Op::Add(dst, a, b);
        code[3] = Op::Return(out);
        let program = Package::decode(&package.encode().unwrap()).unwrap().program;
        let verified = Vm::new(program);
        if [dst, a, b, out].iter().any(|&r| r > 1) {
            assert!(verified.is_err());
        } else {
            let mut expected = [123_i64, 456];
            expected[dst as usize] = expected[a as usize] + expected[b as usize];
            let value = verified.unwrap().call(0, &[]).unwrap();
            assert_eq!(value.int().unwrap(), expected[out as usize]);
        }
    }
}
