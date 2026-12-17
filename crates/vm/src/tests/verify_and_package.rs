use super::*;
use crate::{ExecutionPlan, Step::*};

#[test]
fn verifies_all_operands_even_outside_reachable_code() {
    for (op, expected) in [
        (Op::Jump(4), "invalid branch target 4"),
        (
            Op::SwitchTag(0, vec![(0, 0), (0, 0)], None),
            "duplicate switch tag 0",
        ),
        (
            Op::List(0, vec![], Some(2)),
            "source register 2 out of range",
        ),
        (Op::Not(2, 0), "destination register 2 out of range"),
        (Op::TailCall(1, vec![0]), "expects 2 arguments"),
        (Op::Call(0, 90, vec![]), "invalid function index 90"),
        (
            Op::Closure(0, 1, vec![0, 1, 0]),
            "closure captures 3 registers",
        ),
        (
            Op::Builtin(0, Builtin::Fold, vec![0, 1]),
            "Fold expects 3 arguments",
        ),
    ] {
        let error = diagnostic(program(function(
            "bad",
            0,
            2,
            vec![Op::Int(0, 0), Op::Return(0), op, Op::Return(0)],
        )));
        assert!(error.contains("function 0 `bad`: instruction 2"), "{error}");
        assert!(error.contains(expected), "{error}");
    }
}

#[test]
fn checks_definite_initialization_at_joins_and_entry_points() {
    let error = diagnostic(program(function(
        "join",
        0,
        2,
        vec![
            Op::Bool(0, false),
            Op::SwitchTag(0, vec![(1, 2)], Some(3)),
            Op::Jump(5),
            Op::Int(1, 9),
            Op::Jump(5),
            Op::Return(1),
        ],
    )));
    assert!(
        error.contains("instruction 5 reads uninitialized register 1"),
        "{error}"
    );

    let mut program = program(function("init", 0, 1, vec![Op::Int(0, 0), Op::Return(0)]));
    program.slots.push(Slot {
        kind: SlotKind::Binding,
        owner: 0,
        inputs: vec![],
        function: 1,
        reads: None,
    });
    let error = diagnostic(program);
    assert!(error.contains("invalid function for slot 0"), "{error}");
}

#[test]
fn package_round_trip_preserves_subscription_and_source_metadata() {
    let mut init = function("init", 0, 1, vec![Op::Float(0, 2.25), Op::Return(0)]);
    init.locations = vec![(0, "src/app.gleam:5".into())];
    let mut program = program(init);
    program.effects = true;
    program.subscriptions = Some(2);
    program.model_schema = "demo:Float".into();
    program
        .functions
        .push(function("subscriptions", 1, 1, vec![Op::Return(0)]));
    let package = Package {
        namespace: "demo/app".into(),
        window: Window {
            title: "demo".into(),
            width: 640,
            height: 480,
        },
        template: Template::default(),
        program,
        assets: Default::default(),
        permissions: Vec::new(),
        symbols: Default::default(),
    };
    let bytes = package.encode().unwrap();
    assert!(bytes.starts_with(b"GLUI\x08"));
    let mut vm = Vm::new(Package::decode(&bytes).unwrap().program).unwrap();
    assert!(vm.program().effects);
    assert_eq!(vm.program().model_schema, "demo:Float");
    let model = vm.call(0, &[]).unwrap();
    assert_eq!(
        vm.call(vm.program().subscriptions.unwrap(), &[&model])
            .unwrap()
            .float()
            .unwrap(),
        2.25
    );

    let mut old = bytes;
    old[4] = 5;
    assert!(
        Package::decode(&old)
            .err()
            .unwrap()
            .contains("rebuild the application")
    );
}

#[test]
fn decoded_counter_updates_and_renders_beyond_u32() {
    let mut program = program(function(
        "init",
        0,
        1,
        vec![Op::Int(0, i64::from(u32::MAX)), Op::Return(0)],
    ));
    program.model_schema = "Int".into();
    program.functions[1].code = vec![Op::Add(0, 0, 1), Op::Return(0)];
    program.functions.push(function(
        "count_label",
        1,
        1,
        vec![Op::IntToString(0, 0), Op::Return(0)],
    ));
    program.slots.push(Slot {
        function: 2,
        kind: SlotKind::Binding,
        reads: None,
        owner: 0,
        inputs: vec![],
    });
    let package = Package {
        namespace: "demo/counter".into(),
        window: Window {
            title: "Counter".into(),
            width: 320,
            height: 240,
        },
        template: Template {
            keyframes: vec![],
            styles: vec![Style::default()],
            subs: vec![SubTemplate {
                params: 0,
                sites: vec![root(Content::Element {
                    kind: Kind::Text,
                    style: 0,
                    text: String::new(),
                    placeholder: String::new(),
                    binding: Some(0),
                    click: None,
                    input: None,
                })],
            }],
        },
        program,
        assets: Default::default(),
        permissions: vec![],
        symbols: Default::default(),
    };
    let decoded = Package::decode(&package.encode().unwrap()).unwrap();
    let mut vm = Vm::new(decoded.program).unwrap();
    vm.verify_template(&decoded.template).unwrap();
    let model = vm.call(vm.program().init, &[]).unwrap();
    let updated = vm
        .call(vm.program().update, &[&model, &Value::Int(1)])
        .unwrap();
    let label = vm.call_slot(0, &updated, |_| unreachable!()).unwrap();
    assert_eq!(label.text().unwrap(), "4294967296");
}

#[test]
fn verifies_motion_payloads_before_execution() {
    use glui_bytecode::{
        BezierSpec, EasingSpec, MotionProperty, StyleField, StyleValue, TimingSpec,
    };
    let vm = Vm::new(slot_program(0)).unwrap();
    let mut template = Template {
        keyframes: vec![],
        styles: vec![Style::default()],
        subs: vec![sub(root(Content::Element {
            kind: Kind::Text,
            style: 0,
            text: String::new(),
            placeholder: String::new(),
            binding: None,
            click: None,
            input: None,
        }))],
    };
    let mut verify = |value| {
        let style = &mut template.styles[0];
        style.declarations.clear();
        style.push(Default::default(), value);
        vm.verify_template(&template)
    };
    let curve = BezierSpec::new(0., -0.5, 1., 1.5).unwrap();
    let transition = |c| {
        StyleValue::Transition(
            MotionProperty::Opacity,
            TimingSpec::Tween(50, EasingSpec::CubicBezier(c)),
        )
    };
    verify(transition(curve)).unwrap();
    verify(StyleValue::TransitionDelay(
        MotionProperty::Opacity,
        u32::MAX,
    ))
    .unwrap();
    for invalid in [-0.0_f64, 1.1, f64::NAN, f64::INFINITY] {
        assert!(
            verify(transition(BezierSpec {
                x1: invalid.to_bits(),
                ..curve
            }))
            .is_err()
        );
    }
    assert!(
        verify(StyleValue::Number(
            StyleField::TransitionDelay,
            [-1, 0, 0, 0]
        ))
        .is_err()
    );
}

#[test]
fn verifies_clip_indices_stops_curves_and_total_duration() {
    use glui_bytecode::{
        BezierSpec, ClipRef, EasingSpec, KeyValueSpec as V, KeyframeClip, KeyframeStep,
        PlaybackSpec, StyleValue, TimingSpec,
    };
    let vm = Vm::new(slot_program(0)).unwrap();
    let verify = |index, steps| {
        let mut style = Style::default();
        style.push(
            Default::default(),
            StyleValue::Animation(ClipRef::Static(index), PlaybackSpec::DecorativeLoop),
        );
        vm.verify_template(&Template {
            styles: vec![style],
            subs: vec![sub(column())],
            keyframes: vec![KeyframeClip {
                initial: vec![],
                steps,
            }],
        })
    };
    let step = |ms| KeyframeStep {
        timing: TimingSpec::Spring(ms),
        values: vec![V::Opacity(100)],
    };
    verify(0, vec![step(1); 128]).unwrap();
    let mut movement = step(1);
    movement.values = vec![V::TranslatePercent(-150, 100)];
    verify(0, vec![movement.clone()]).unwrap();
    movement.values.push(V::TranslateInlinePercent(50));
    assert!(verify(0, vec![movement]).is_err());
    for value in [
        V::TranslatePercent(0, i16::MIN),
        V::TranslateInlinePercent(i16::MIN),
    ] {
        let mut invalid = step(1);
        invalid.values = vec![value];
        assert!(verify(0, vec![invalid]).is_err());
    }
    assert!(verify(1, vec![step(1)]).is_err());
    assert!(verify(0, vec![step(0)]).is_err());
    assert!(verify(0, vec![step(1); 129]).is_err());
    assert!(verify(0, vec![step(u32::MAX), step(1)]).is_err());
    let mut invalid = step(1);
    invalid.values.push(V::Opacity(90));
    assert!(verify(0, vec![invalid]).is_err());
    let mut invalid = step(1);
    let mut curve = BezierSpec::new(0., 0., 1., 1.).unwrap();
    curve.y2 = f64::INFINITY.to_bits();
    invalid.timing = TimingSpec::Tween(100, EasingSpec::CubicBezier(curve));
    assert!(verify(0, vec![invalid]).is_err());
}

fn slot_program(count: usize) -> Program {
    let mut p = program(function("init", 0, 1, vec![Op::Int(0, 0), Op::Return(0)]));
    p.functions
        .push(function("read", 1, 1, vec![Op::Return(0)]));
    p.slots = vec![
        Slot {
            function: 2,
            reads: None,
            owner: 0,
            inputs: vec![],
            kind: SlotKind::Derived
        };
        count
    ];
    p
}

#[test]
fn slot_inputs_must_be_unique_earlier_derived_parameters() {
    let mut p = slot_program(3);
    p.slots[1].function = 1;
    p.slots[1].inputs = vec![SlotInput::Derived(0)];
    Vm::new(p.clone()).unwrap();
    for input in [1, 2, usize::MAX] {
        let mut invalid = p.clone();
        invalid.slots[1].inputs[0] = SlotInput::Derived(input);
        assert!(diagnostic(invalid).contains("must precede slot 1"));
    }
    let mut invalid = p.clone();
    invalid.slots[0].kind = SlotKind::Binding;
    assert!(diagnostic(invalid).contains("not derived"));
    let mut invalid = p.clone();
    invalid.slots[1].function = 2;
    assert!(diagnostic(invalid).contains("expects 1 arguments, got 2"));
    p.functions
        .push(function("pair", 3, 3, vec![Op::Return(2)]));
    p.slots[2].function = 3;
    p.slots[2].inputs = vec![SlotInput::Derived(1), SlotInput::Derived(0)];
    Vm::new(p.clone()).unwrap();
    p.slots[2].inputs[0] = SlotInput::Derived(0);
    assert!(diagnostic(p).contains("duplicate input"));
}

#[test]
fn slot_fan_in_is_bounded_even_with_matching_arity() {
    for count in [256, 257] {
        let mut p = slot_program(count + 1);
        let arity = count as u16 + 1;
        p.functions
            .push(function("join", arity, arity, vec![Op::Return(0)]));
        p.slots[count].function = 3;
        p.slots[count].inputs = (0..count).map(SlotInput::Derived).collect();
        if count == 256 {
            Vm::new(p).unwrap();
        } else {
            assert!(diagnostic(p).contains("too many inputs"));
        }
    }
}

#[test]
fn template_requires_one_target_per_binding_and_valid_styles_and_roots() {
    let mut p = slot_program(2);
    p.slots[1].kind = SlotKind::Binding;
    let vm = Vm::new(p).unwrap();
    let check = |site| {
        vm.verify_template(&Template {
            subs: vec![SubTemplate {
                params: 0,
                sites: vec![site],
            }],
            keyframes: vec![],
            styles: vec![Style::default()],
        })
    };
    let element = |style, binding, modifiers| Site {
        parent: None,
        content: Content::Element {
            kind: Kind::Text,
            style,
            text: String::new(),
            placeholder: String::new(),
            binding,
            click: None,
            input: None,
        },
        modifiers,
    };
    for (content, reason) in [
        (element(0, None, vec![]), "unbound UI slot"),
        (
            element(0, Some(1), vec![Modifier::Style(StyleSource::Dynamic(1))]),
            "duplicate binding",
        ),
        (element(0, Some(0), vec![]), "derived slot"),
        (element(0, Some(2), vec![]), "invalid UI binding"),
        (element(1, Some(1), vec![]), "invalid style index"),
        (
            element(0, Some(1), vec![Modifier::Style(StyleSource::Static(1))]),
            "invalid style index",
        ),
        (
            root(Content::Fragment {
                slot: 1,
                shape: FragmentShape::Children,
            }),
            "cannot be the root",
        ),
        (
            root(Content::Fragment {
                slot: 0,
                shape: FragmentShape::Node,
            }),
            "derived slot",
        ),
    ] {
        let error = check(content).unwrap_err();
        assert!(error.to_string().contains(reason), "{error}");
    }
    for slot in [0, 1, usize::MAX] {
        for modifier in [
            Modifier::Attr(AttrSource::Fixed {
                key: "title".into(),
                value: slot,
            }),
            Modifier::Attr(AttrSource::Dynamic(slot)),
            Modifier::Handler(HandlerSource::Fixed {
                name: "click".into(),
                capture: false,
                callback: slot,
            }),
            Modifier::Handler(HandlerSource::Dynamic(slot)),
            Modifier::Style(StyleSource::Dynamic(slot)),
            Modifier::Lifecycle(slot),
        ] {
            let result = check(element(0, None, vec![modifier]));
            assert_eq!(result.is_ok(), slot == 1, "{result:?}");
        }
    }
}

fn root(content: Content) -> Site {
    Site {
        parent: None,
        content,
        modifiers: vec![],
    }
}

fn column() -> Site {
    root(Content::Element {
        kind: Kind::Column,
        style: 0,
        text: String::new(),
        placeholder: String::new(),
        binding: None,
        click: None,
        input: None,
    })
}

fn sub(site: Site) -> SubTemplate {
    SubTemplate {
        params: 0,
        sites: vec![site],
    }
}

fn branch(selector: usize, arms: Vec<usize>) -> Site {
    root(Content::Branch {
        selector,
        arms,
        shape: FragmentShape::Node,
    })
}

fn scoped() -> (Program, Template) {
    // Root branch -> keyed arm -> row branch -> fragment; the second
    // outer arm has its own derived, then execution resumes in the root.
    let mut p = slot_program(10);
    for (s, owner) in p.slots.iter_mut().zip([0, 0, 1, 1, 3, 3, 4, 2, 2, 0]) {
        s.owner = owner;
    }
    for i in [1, 3, 5, 6, 8] {
        p.slots[i].kind = SlotKind::Binding;
    }
    for (i, input) in [
        (3, SlotInput::Derived(2)),
        (4, SlotInput::Param { owner: 3, index: 0 }),
        (5, SlotInput::Derived(0)),
        (8, SlotInput::Derived(7)),
        (9, SlotInput::Derived(0)),
    ] {
        p.slots[i].inputs = vec![input];
        p.slots[i].function = 1;
    }
    p.functions.push(function("row", 3, 3, vec![Op::Return(1)]));
    p.slots[6].inputs = vec![
        SlotInput::Derived(4),
        SlotInput::Param { owner: 3, index: 0 },
    ];
    p.slots[6].function = 3;
    let fragment = |slot| {
        root(Content::Fragment {
            slot,
            shape: FragmentShape::Node,
        })
    };
    let mut subs = vec![
        sub(branch(1, vec![1, 2])),
        sub(root(Content::Keyed { list: 3, row: 3 })),
        sub(fragment(8)),
        sub(branch(5, vec![4])),
        sub(fragment(6)),
    ];
    subs[3].params = 1;
    for s in &mut subs {
        s.sites[0]
            .modifiers
            .push(Modifier::Style(StyleSource::Static(0)));
    }
    (
        p,
        Template {
            keyframes: vec![],
            styles: vec![Style::default()],
            subs,
        },
    )
}

#[test]
fn flat_plan_evaluates_derived_and_binding_slots() {
    let mut p = slot_program(2);
    p.slots[1].kind = SlotKind::Binding;
    let t = Template {
        keyframes: vec![],
        styles: vec![],
        subs: vec![sub(root(Content::Fragment {
            slot: 1,
            shape: FragmentShape::Node,
        }))],
    };
    assert_eq!(
        Vm::new(p).unwrap().verify_execution_plan(&t).unwrap(),
        ExecutionPlan {
            blocks: vec![vec![Evaluate(0), Evaluate(1)]],
        }
    );
}

#[test]
fn lexical_blocks_resume_after_nested_rows_and_preserve_static_arms() {
    let (mut p, mut t) = scoped();
    t.subs.push(sub(column()));
    let outer = &mut t.subs[0].sites[0];
    outer.content = branch(1, vec![1, 5, 2]).content;
    outer
        .modifiers
        .push(Modifier::Style(StyleSource::Dynamic(9)));
    p.slots[9].kind = SlotKind::Binding;
    assert_eq!(
        Vm::new(p).unwrap().verify_execution_plan(&t).unwrap(),
        ExecutionPlan {
            blocks: vec![
                vec![
                    Evaluate(0),
                    Select {
                        site: 0,
                        selector: 1,
                        shape: FragmentShape::Node,
                        arms: vec![1, 5, 2],
                    },
                    Evaluate(9),
                ],
                vec![
                    Evaluate(2),
                    DeferRows {
                        site: 0,
                        list: 3,
                        row: 3,
                    },
                ],
                vec![Evaluate(7), Evaluate(8)],
                vec![
                    Evaluate(4),
                    Select {
                        site: 0,
                        selector: 5,
                        shape: FragmentShape::Node,
                        arms: vec![4],
                    },
                ],
                vec![Evaluate(6)],
                vec![],
            ],
        }
    );
}

#[test]
fn keyed_and_branch_steps_follow_slot_order_not_site_order() {
    let mut p = slot_program(6);
    for (slot, owner) in p.slots.iter_mut().zip([0, 1, 1, 1, 0, 0]) {
        slot.owner = owner;
        slot.kind = SlotKind::Binding;
    }
    p.slots[1].kind = SlotKind::Derived;
    let mut row = sub(branch(2, vec![2]));
    row.params = 1;
    row.sites[0]
        .modifiers
        .push(Modifier::Style(StyleSource::Dynamic(3)));
    let mut parent = sub(column());
    for mut child in [
        root(Content::Fragment {
            slot: 5,
            shape: FragmentShape::Node,
        }),
        branch(4, vec![3]),
        root(Content::Keyed { list: 0, row: 1 }),
    ] {
        child.parent = Some(0);
        parent.sites.push(child);
    }
    let t = Template {
        keyframes: vec![],
        styles: vec![Style::default()],
        subs: vec![parent, row, sub(column()), sub(column())],
    };
    assert_eq!(
        Vm::new(p).unwrap().verify_execution_plan(&t).unwrap(),
        ExecutionPlan {
            blocks: vec![
                vec![
                    DeferRows {
                        site: 3,
                        list: 0,
                        row: 1,
                    },
                    Select {
                        site: 2,
                        selector: 4,
                        shape: FragmentShape::Node,
                        arms: vec![3],
                    },
                    Evaluate(5),
                ],
                vec![
                    Evaluate(1),
                    Select {
                        site: 0,
                        selector: 2,
                        shape: FragmentShape::Node,
                        arms: vec![2],
                    },
                    Evaluate(3),
                ],
                vec![],
                vec![],
            ],
        }
    );
}

#[test]
fn scoped_slot_streams_model_derived_and_nested_parameters_at_fan_in_limit() {
    let (mut p, mut t) = scoped();
    t.subs[4].params = 254;
    p.slots[6]
        .inputs
        .extend((0..254).map(|index| SlotInput::Param { owner: 4, index }));
    p.functions[3] = function(
        "nested",
        257,
        257,
        vec![
            Op::Sub(0, 0, 1),
            Op::Mul(0, 0, 2),
            Op::Add(0, 0, 256),
            Op::Return(0),
        ],
    );
    let mut vm = Vm::new(p).unwrap();
    vm.verify_template(&t).unwrap();
    let derived = Value::Int(3);
    let row = Value::Int(7);
    let params: Vec<_> = (0..254).map(Value::Int).collect();
    let result = vm
        .call_slot(6, &Value::Int(10), |input| match *input {
            SlotInput::Derived(4) => &derived,
            SlotInput::Param { owner: 3, index: 0 } => &row,
            SlotInput::Param { owner: 4, index } => &params[usize::from(index)],
            _ => panic!("unexpected input {input:?}"),
        })
        .unwrap();
    assert!(matches!(result, Value::Int(302)));
}

#[test]
fn scoped_inputs_require_dominance_and_visible_parameters() {
    let (p, t) = scoped();
    Vm::new(p.clone()).unwrap().verify_template(&t).unwrap();
    for (i, input) in [
        (8, SlotInput::Derived(2)), // sibling
        (9, SlotInput::Derived(7)), // outgoing arm
        (9, SlotInput::Derived(4)), // nested row
        (6, SlotInput::Param { owner: 3, index: 1 }),
        (6, SlotInput::Param { owner: 0, index: 0 }),
        (
            6,
            SlotInput::Param {
                owner: usize::MAX,
                index: 0,
            },
        ),
        (8, SlotInput::Param { owner: 3, index: 0 }),
        (3, SlotInput::Param { owner: 3, index: 0 }),
    ] {
        let mut bad = p.clone();
        bad.slots[i].inputs[0] = input.clone();
        assert!(
            Vm::new(bad).unwrap().verify_template(&t).is_err(),
            "{i}: {input:?}"
        );
    }
    let mut bad = p;
    bad.slots[6].inputs[0] = bad.slots[6].inputs[1].clone();
    assert!(diagnostic(bad).contains("duplicate input"));
}

#[test]
fn lexical_spans_exclude_interleaving_and_late_parent_inputs() {
    let (p, t) = scoped();
    for (i, owner) in [(0, 1), (2, 0), (4, 1), (7, 0), (9, 1), (9, usize::MAX)] {
        let mut bad = p.clone();
        bad.slots[i].owner = owner;
        assert!(
            Vm::new(bad).unwrap().verify_template(&t).is_err(),
            "{i}: {owner}"
        );
    }
    let mut reversed = t.clone();
    reversed.subs[0].sites[0] = branch(1, vec![2, 1]);
    assert!(
        Vm::new(p.clone())
            .unwrap()
            .verify_template(&reversed)
            .is_err()
    );
    let mut bad = p;
    bad.slots[4].owner = 0;
    bad.slots[4].inputs.clear();
    bad.slots[4].function = 2;
    bad.slots[5].inputs[0] = SlotInput::Derived(4);
    assert!(Vm::new(bad).unwrap().verify_template(&t).is_err());
}

#[test]
fn every_arm_and_row_is_owned_and_checked_even_when_inactive() {
    let (p, t) = scoped();
    let vm = Vm::new(p).unwrap();
    let reject = |change: fn(&mut Vec<SubTemplate>)| {
        let mut copy = t.clone();
        change(&mut copy.subs);
        assert!(vm.verify_template(&copy).is_err(), "{:?}", copy.subs);
    };
    reject(|s| s.clear());
    reject(|s| s[0].params = 1);
    reject(|s| s.push(sub(column())));
    reject(|s| s[0] = sub(branch(1, vec![])));
    reject(|s| s[0] = sub(branch(1, vec![1, 2, 1])));
    reject(|s| s[0] = sub(branch(1, vec![1, 2, usize::MAX])));
    reject(|s| s[3].sites[0] = branch(5, vec![1, 4]));
    reject(|s| s[1].sites[0] = root(Content::Keyed { list: 3, row: 0 }));
    reject(|s| s[3].params = 2);
    reject(|s| s[2].sites[0].modifiers = vec![Modifier::Style(StyleSource::Static(1))]);
    reject(|s| s[0].sites[0] = branch(3, vec![1, 2]));
    reject(|s| s[1].sites[0] = root(Content::Keyed { list: 2, row: 3 }));
    reject(|s| s[2].sites[0].parent = Some(0));
    reject(|s| s[2].sites[0].parent = Some(usize::MAX));
    reject(|s| s[2].sites.push(column()));
    reject(|s| s[3].sites.push(column()));
    reject(|s| {
        s[4].sites[0] = root(Content::Fragment {
            slot: 6,
            shape: FragmentShape::Children,
        })
    });
    reject(|s| {
        let mut child = column();
        child.parent = Some(0);
        s[2].sites.push(child);
    });
}

#[test]
fn children_arms_allow_empty_and_multiple_roots_but_no_range_modifiers() {
    let mut p = slot_program(3);
    for (slot, owner) in p.slots.iter_mut().zip([0, 2, 2]) {
        slot.owner = owner;
        slot.kind = SlotKind::Binding;
    }
    let vm = Vm::new(p).unwrap();
    let range = |selector, arms| {
        root(Content::Branch {
            selector,
            arms,
            shape: FragmentShape::Children,
        })
    };
    let mut t = Template {
        keyframes: vec![],
        styles: vec![Style::default()],
        subs: vec![
            sub(column()),
            SubTemplate::default(),
            sub(range(1, vec![3])),
            sub(column()),
        ],
    };
    let mut child = range(0, vec![1, 2]);
    child.parent = Some(0);
    t.subs[0].sites.push(child);
    t.subs[2].sites.push(root(Content::Fragment {
        slot: 2,
        shape: FragmentShape::Children,
    }));
    vm.verify_template(&t).unwrap();
    for (owner, i) in [(0, 1), (2, 0), (2, 1)] {
        let mut bad = t.clone();
        bad.subs[owner].sites[i]
            .modifiers
            .push(Modifier::Style(StyleSource::Static(0)));
        assert!(vm.verify_template(&bad).is_err());
    }
    t.subs[0].sites[1] = branch(0, vec![1, 2]);
    t.subs[0].sites[1].parent = Some(0);
    assert!(
        vm.verify_template(&t)
            .unwrap_err()
            .to_string()
            .contains("exactly one root")
    );
}

#[test]
fn structural_depth_is_bounded_across_subtemplates() {
    for n in [abi::UI_DEPTH_LIMIT, abi::UI_DEPTH_LIMIT + 1] {
        let mut p = slot_program(n - 1);
        let mut t = Template {
            keyframes: vec![],
            styles: vec![Style::default()],
            subs: vec![],
        };
        for (i, slot) in p.slots.iter_mut().enumerate() {
            slot.kind = SlotKind::Binding;
            slot.owner = i;
            t.subs.push(sub(branch(i, vec![i + 1])));
        }
        t.subs.push(sub(column()));
        assert_eq!(
            Vm::new(p).unwrap().verify_template(&t).is_ok(),
            n == abi::UI_DEPTH_LIMIT
        );
    }
}

#[test]
fn template_rejects_interleaved_non_preorder_children() {
    let vm = Vm::new(slot_program(0)).unwrap();
    let mut a = column();
    a.parent = Some(0);
    let mut b = column();
    b.parent = Some(0);
    let mut interleaved = column();
    interleaved.parent = Some(1);
    let template = Template {
        keyframes: vec![],
        styles: vec![Style::default()],
        subs: vec![SubTemplate {
            params: 0,
            sites: vec![column(), a, b, interleaved],
        }],
    };
    assert!(
        vm.verify_template(&template)
            .unwrap_err()
            .to_string()
            .contains("invalid parent at site 3")
    );
}

#[test]
fn verifies_subscription_arity_and_source_table_order() {
    let mut wrong_arity = program(function(
        "init",
        0,
        0,
        vec![Op::Panic("unreachable".into())],
    ));
    wrong_arity.subscriptions = Some(1);
    assert!(diagnostic(wrong_arity).contains("invalid subscriptions entry point"));

    let mut init = function("init", 0, 1, vec![Op::Int(0, 1), Op::Return(0)]);
    init.locations = vec![(1, "src/app.gleam:2".into()), (0, "src/app.gleam:1".into())];
    assert!(diagnostic(program(init)).contains("source locations must be strictly increasing"));
}

#[test]
fn reports_panics_at_the_actual_instruction_and_its_caller() {
    let mut init = function(
        "init",
        0,
        2,
        vec![
            Op::Closure(0, 2, vec![]),
            Op::Apply(1, 0, vec![]),
            Op::Return(1),
        ],
    );
    init.locations = vec![(1, "src/app.gleam:12".into())];
    let mut program = program(init);
    let mut lambda = function(
        "init$lambda",
        0,
        1,
        vec![
            Op::Text(0, "invalid input".into()),
            Op::PanicValue(0),
            Op::Panic("unreachable".into()),
        ],
    );
    lambda.locations = vec![
        (0, "src/app.gleam:23".into()),
        (2, "src/app.gleam:27".into()),
    ];
    program.functions.push(lambda);
    let error = format!("{:#}", Vm::new(program).unwrap().call(0, &[]).unwrap_err());
    assert!(
        error.contains("src/app.gleam:12 (instruction 1)"),
        "{error}"
    );
    assert!(
        error.contains("src/app.gleam:23 (instruction 1)"),
        "{error}"
    );
    assert!(error.ends_with("invalid input"), "{error}");
}

#[test]
fn pooled_literals_share_storage_even_between_functions() {
    use std::rc::Rc;
    let mut program = program(function(
        "init",
        0,
        1,
        vec![Op::Text(0, "constant".into()), Op::Return(0)],
    ));
    program.functions[1].code = vec![Op::Text(0, "constant".into()), Op::Return(0)];
    let mut vm = Vm::new(program).unwrap();
    let Value::Text(first) = vm.call(0, &[]).unwrap() else {
        panic!("expected text")
    };
    let Value::Text(second) = vm.call(1, &[&Value::Int(0), &Value::Int(0)]).unwrap() else {
        panic!("expected text")
    };
    assert_eq!(first.as_str(), "constant");
    assert!(Rc::ptr_eq(&first, &second));
}

#[test]
fn rejects_oversized_literals_even_in_unreachable_instructions() {
    let mut program = program(function(
        "init",
        0,
        1,
        vec![
            Op::Int(0, 0),
            Op::Return(0),
            Op::Text(0, "__".repeat(500_001)),
            Op::Return(0),
        ],
    ));
    program.functions[0].locations = vec![(2, "large.gleam:12".into())];
    let error = diagnostic(program);
    assert!(error.contains("instruction 2"));
    assert!(
        error.contains("bytecode string exceeds the literal size limit"),
        "{error}"
    );
}

#[test]
fn rejects_source_labels_that_amplify_recursive_error_messages() {
    let mut init = function("init", 0, 1, vec![Op::Call(0, 0, vec![]), Op::Return(0)]);
    init.locations = vec![(0, "path.gleam\u{200b}".repeat(500))];
    let error = diagnostic(program(init));
    assert!(
        error.contains("diagnostic label at instruction 0 exceeds the size limit"),
        "{error}"
    );
}
