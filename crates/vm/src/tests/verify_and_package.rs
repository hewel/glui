use super::*;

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
    assert!(bytes.starts_with(b"GLUI\x05"));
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
    old[4] = 4;
    assert!(
        Package::decode(&old)
            .err()
            .unwrap()
            .contains("rebuild the application")
    );
}

fn slot_program(count: usize) -> Program {
    let mut p = program(function("init", 0, 1, vec![Op::Int(0, 0), Op::Return(0)]));
    p.functions
        .push(function("read", 1, 1, vec![Op::Return(0)]));
    p.slots = vec![
        Slot {
            function: 2,
            reads: None,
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
    p.slots[1].inputs = vec![0];
    Vm::new(p.clone()).unwrap();
    for input in [1, 2, usize::MAX] {
        let mut invalid = p.clone();
        invalid.slots[1].inputs[0] = input;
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
    p.slots[2].inputs = vec![1, 0];
    Vm::new(p.clone()).unwrap();
    p.slots[2].inputs[0] = 0;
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
        p.slots[count].inputs = (0..count).collect();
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
    let check = |content| {
        vm.verify_template(&Template {
            sites: vec![Site {
                parent: None,
                content,
            }],
            styles: vec![Style::default()],
        })
    };
    let element = |style, binding, modifiers| Content::Element {
        kind: Kind::Text,
        style,
        text: String::new(),
        placeholder: String::new(),
        binding,
        click: None,
        input: None,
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
            Content::Fragment {
                slot: 1,
                shape: FragmentShape::Children,
            },
            "cannot be the root",
        ),
        (
            Content::Fragment {
                slot: 0,
                shape: FragmentShape::Node,
            },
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
        ] {
            let result = check(element(0, None, vec![modifier]));
            assert_eq!(result.is_ok(), slot == 1, "{result:?}");
        }
    }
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
