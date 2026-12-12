use super::{Value, Vm};
use ui_bytecode::{
    Binary, BitKind, BitSegment, BitSize, BitSpec, Builtin, Endian, Function, Op, Package, Program,
    Slot, Template, Window,
};

fn function(name: &str, arity: u16, registers: u16, code: Vec<Op>) -> Function {
    Function {
        name: name.into(),
        arity,
        registers,
        code,
        locations: vec![],
    }
}

fn program(init: Function) -> Program {
    Program {
        functions: vec![init, function("update", 2, 2, vec![Op::Return(0)])],
        init: 0,
        update: 1,
        slots: vec![],
        effects: false,
        subscriptions: None,
        model_schema: String::new(),
    }
}

fn diagnostic(program: Program) -> String {
    format!(
        "{:#}",
        Vm::new(program)
            .err()
            .expect("malformed bytecode should be rejected")
    )
}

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
        function: 1,
        reads: None,
    });
    let error = diagnostic(program);
    assert!(error.contains("invalid function for slot 0"), "{error}");
}

#[test]
fn tail_calls_parallel_copy_arguments_without_consuming_call_depth() {
    let mut program = program(function(
        "init",
        0,
        4,
        vec![
            Op::Int(0, 129),
            Op::Int(1, 4),
            Op::Int(2, 9),
            Op::Call(3, 2, vec![0, 1, 2]),
            Op::Sub(3, 3, 1),
            Op::Return(3),
        ],
    ));
    program.functions.push(function(
        "swap",
        3,
        5,
        vec![
            Op::Int(3, 0),
            Op::Le(4, 0, 3),
            Op::SwitchTag(4, vec![(1, 6)], Some(3)),
            Op::Int(3, 1),
            Op::Sub(0, 0, 3),
            Op::TailCall(2, vec![0, 2, 1]),
            Op::Return(1),
        ],
    ));
    let mut vm = Vm::new(program).unwrap();
    assert_eq!(vm.call(0, &[]).unwrap().int().unwrap(), 5);
}

#[test]
fn captures_precede_arguments_and_compare_structurally() {
    let mut program = program(function(
        "init",
        0,
        4,
        vec![
            Op::Int(0, 8),
            Op::List(1, vec![0], None),
            Op::Closure(2, 2, vec![1]),
            Op::Int(0, 3),
            Op::Apply(3, 2, vec![0]),
            Op::Return(3),
        ],
    ));
    program.functions[1].code = vec![Op::Closure(1, 2, vec![0]), Op::Return(1)];
    program.functions.push(function(
        "subtract_from_head",
        2,
        2,
        vec![Op::Field(0, 0, 0), Op::Sub(0, 0, 1), Op::Return(0)],
    ));
    let mut vm = Vm::new(program).unwrap();
    assert_eq!(vm.call(0, &[]).unwrap().int().unwrap(), 5);
    let closure = |vm: &mut Vm, n| {
        vm.call(
            1,
            &[
                &Value::sequence(vec![Value::Int(n)]).unwrap(),
                &Value::Int(0),
            ],
        )
        .unwrap()
    };
    let a = closure(&mut vm, 8);
    let b = closure(&mut vm, 8);
    let c = closure(&mut vm, 2);
    assert!(vm.same(&a, &b).unwrap());
    assert!(!vm.same(&a, &c).unwrap());
    assert_eq!(vm.apply(&b, &[&Value::Int(11)]).unwrap().int().unwrap(), -3);
    assert!(vm.apply(&a, &[]).is_err());
}

#[test]
fn version_three_preserves_subscription_and_source_metadata() {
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
    };
    let bytes = package.encode().unwrap();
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
    old[4] = 2;
    assert!(
        Package::decode(&old)
            .err()
            .unwrap()
            .contains("rebuild the application")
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
fn numeric_binary_operations_handle_zero_and_integer_edges() {
    let mut program = program(function("init", 0, 0, vec![Op::Panic("unused".into())]));
    for kind in [Binary::Div, Binary::Rem, Binary::FDiv, Binary::FLe] {
        program.functions.push(function(
            "binary",
            2,
            2,
            vec![Op::Binary(0, kind, 0, 1), Op::Return(0)],
        ));
    }
    let mut vm = Vm::new(program).unwrap();
    let mut eval = |id, left: Value, right: Value| vm.call(id, &[&left, &right]);
    assert_eq!(
        eval(2, Value::Int(-13), Value::Int(4))
            .unwrap()
            .int()
            .unwrap(),
        -3
    );
    assert_eq!(
        eval(2, Value::Int(13), Value::Int(0))
            .unwrap()
            .int()
            .unwrap(),
        0
    );
    assert!(
        format!(
            "{:#}",
            eval(2, Value::Int(i64::MIN), Value::Int(-1)).unwrap_err()
        )
        .contains("integer division overflow")
    );
    assert_eq!(
        eval(3, Value::Int(i64::MIN), Value::Int(-1))
            .unwrap()
            .int()
            .unwrap(),
        0
    );
    assert_eq!(
        eval(3, Value::Int(-13), Value::Int(4))
            .unwrap()
            .int()
            .unwrap(),
        -1
    );
    assert_eq!(
        eval(4, Value::Float(1.5), Value::Float(-0.0))
            .unwrap()
            .float()
            .unwrap(),
        0.0
    );
    assert!(matches!(
        eval(5, Value::Float(1.5), Value::Float(1.51)).unwrap(),
        Value::Bool(true)
    ));
}

#[test]
fn string_prefix_patterns_extract_only_the_exact_unicode_prefix() {
    let mut program = program(function("init", 0, 0, vec![Op::Panic("unused".into())]));
    program.functions.push(function(
        "prefix",
        1,
        1,
        vec![
            Op::StripPrefix(0, 0, "鼠🙂".into()),
            Op::SwitchTag(0, vec![(1, 2)], Some(4)),
            Op::Field(0, 0, 0),
            Op::Return(0),
            Op::Text(0, "fallback".into()),
            Op::Return(0),
        ],
    ));
    let mut vm = Vm::new(program).unwrap();
    let mut suffix = |text| vm.call(2, &[&Value::string(text)]).unwrap();
    assert_eq!(suffix("鼠🙂tail").text().unwrap(), "tail");
    assert_eq!(suffix("鼠").text().unwrap(), "fallback");
    assert_eq!(suffix("鼠🙃tail").text().unwrap(), "fallback");
}

fn bit(kind: BitKind, size: BitSize) -> BitSpec {
    BitSpec {
        kind,
        size,
        endian: Endian::Big,
        signed: false,
    }
}

#[test]
fn bit_segments_support_unaligned_little_endian_and_signed_patterns() {
    let three_bits = bit(BitKind::Int, BitSize::Fixed(3));
    let signed = BitSpec {
        endian: Endian::Little,
        signed: true,
        ..bit(BitKind::Int, BitSize::Dynamic(1, 4))
    };
    let mut program = program(function(
        "build_bits",
        0,
        5,
        vec![
            Op::Int(0, 5),
            Op::Int(1, 3),
            Op::Int(2, -7),
            Op::Int(3, 1),
            Op::BitArray(
                4,
                vec![
                    BitSegment {
                        value: 0,
                        spec: three_bits,
                    },
                    BitSegment {
                        value: 2,
                        spec: signed,
                    },
                    BitSegment {
                        value: 3,
                        spec: bit(BitKind::Int, BitSize::Fixed(1)),
                    },
                ],
            ),
            Op::Return(4),
        ],
    ));
    program.functions.push(function(
        "match_bits",
        2,
        2,
        vec![
            Op::BitTake(0, 0, three_bits),
            Op::Field(0, 0, 1),
            Op::BitTake(0, 0, signed),
            Op::Return(0),
        ],
    ));
    let mut vm = Vm::new(program).unwrap();
    let input = Value::bit_array(vec![0xbf, 0x3f]);
    let produced = vm.call(0, &[]).unwrap();
    assert_eq!(produced.bits().unwrap().bytes(), Some(&[0xbf, 0x3f][..]));

    let extracted = vm.call(2, &[&input, &Value::Int(3)]).unwrap();
    assert_eq!(extracted.field(0).unwrap().int().unwrap(), -7);
    let rest = extracted.field(1).unwrap().bits().unwrap();
    assert_eq!(rest.len(), 1);
    assert!(rest.bytes().is_none());
    for invalid_size in [-1, 4, i64::MAX] {
        let extracted = vm.call(2, &[&input, &Value::Int(invalid_size)]).unwrap();
        assert!(matches!(extracted, Value::Variant(v) if v.tag == 0));
    }
}

#[test]
fn bit_sizes_follow_explicit_units_and_bound_construction_work() {
    let mut program = program(function("init", 0, 0, vec![Op::Panic("unused".into())]));
    let int = bit(BitKind::Int, BitSize::Dynamic(0, 1));
    program.functions.push(function(
        "integer_segment",
        1,
        2,
        vec![
            Op::Int(1, 17),
            Op::BitArray(
                1,
                vec![BitSegment {
                    value: 1,
                    spec: int,
                }],
            ),
            Op::Return(1),
        ],
    ));
    let bytes = bit(BitKind::Bytes, BitSize::Dynamic(1, 2));
    program.functions.push(function(
        "bytes_override",
        2,
        2,
        vec![Op::BitTake(0, 0, bytes), Op::Return(0)],
    ));
    let mut vm = Vm::new(program).unwrap();
    let empty = vm.call(2, &[&Value::Int(-1)]).unwrap();
    assert!(empty.bits().unwrap().is_empty());
    let six = vm.call(2, &[&Value::Int(6)]).unwrap();
    let matched = vm.call(3, &[&six, &Value::Int(3)]).unwrap();
    assert!(vm.same(matched.field(0).unwrap(), &six).unwrap());
    assert!(matched.field(1).unwrap().bits().unwrap().is_empty());
    let error = format!("{:#}", vm.call(2, &[&Value::Int(2_000_000)]).unwrap_err());
    assert!(error.contains("execution budget exceeded"), "{error}");
}

#[test]
fn packed_unicode_rejects_invalid_surrogates_and_half_precision_is_exact() {
    let mut program = program(function(
        "half",
        0,
        2,
        vec![
            Op::Float(0, 1.5),
            Op::BitArray(
                1,
                vec![BitSegment {
                    value: 0,
                    spec: bit(BitKind::Float, BitSize::Fixed(16)),
                }],
            ),
            Op::Return(1),
        ],
    ));
    let utf16 = BitSpec {
        endian: Endian::Little,
        ..bit(BitKind::Utf16Codepoint, BitSize::Default)
    };
    program.functions.push(function(
        "unicode",
        1,
        1,
        vec![Op::BitTake(0, 0, utf16), Op::Return(0)],
    ));
    let mut vm = Vm::new(program).unwrap();
    assert_eq!(
        vm.call(0, &[]).unwrap().bits().unwrap().bytes(),
        Some(&[0x3e, 0][..])
    );
    let encoded = Value::bit_array(vec![0x3d, 0xd8, 0x42, 0xde, 0x39]);
    let matched = vm.call(2, &[&encoded]).unwrap();
    assert_eq!(
        matched.field(0).unwrap().int().unwrap(),
        i64::from(u32::from('🙂'))
    );
    assert_eq!(
        matched.field(1).unwrap().bits().unwrap().bytes(),
        Some(&[0x39][..])
    );
    let invalid = Value::bit_array(vec![0x3d, 0xd8]);
    assert!(matches!(vm.call(2, &[&invalid]).unwrap(), Value::Variant(v) if v.tag == 0));
}

#[test]
fn rejects_uninitialized_bit_segment_sizes_and_excessive_flow_states() {
    let spec = bit(BitKind::Int, BitSize::Dynamic(1, 8));
    let error = diagnostic(program(function(
        "init",
        0,
        2,
        vec![
            Op::Int(0, 9),
            Op::BitArray(0, vec![BitSegment { value: 0, spec }]),
            Op::Return(0),
        ],
    )));
    assert!(
        error.contains("instruction 1 reads uninitialized register 1"),
        "{error}"
    );

    // With maximal register count, this many independent blocks would require
    // more than the verifier's bounded register-flow state space.
    let code = (0..4_000).map(Op::Jump).collect();
    let error = diagnostic(program(function("init", 0, u16::MAX, code)));
    assert!(
        error.contains("register flow exceeds the verification size limit"),
        "{error}"
    );
}

#[test]
fn higher_order_tail_calls_reuse_frames_and_keep_captures_first() {
    let mut program = program(function(
        "init",
        0,
        2,
        vec![
            Op::Int(0, 1000),
            Op::Closure(1, 2, vec![0]),
            Op::TailApply(1, vec![0, 1]),
        ],
    ));
    program.functions.push(function(
        "count",
        3,
        5,
        vec![
            Op::Int(3, 0),
            Op::Le(4, 1, 3),
            Op::SwitchTag(4, vec![(1, 6)], Some(3)),
            Op::Int(3, 1),
            Op::Sub(1, 1, 3),
            Op::TailApply(2, vec![1, 2]),
            Op::Return(0),
        ],
    ));
    assert_eq!(
        Vm::new(program)
            .unwrap()
            .call(0, &[])
            .unwrap()
            .int()
            .unwrap(),
        1000
    );
}

#[test]
fn long_prepend_and_tail_loops_fit_one_execution_budget() {
    let mut program = program(function(
        "init",
        0,
        5,
        vec![
            Op::Int(0, 20_000),
            Op::Int(1, 1),
            Op::List(2, vec![], None),
            Op::Int(3, 0),
            Op::List(2, vec![0], Some(2)),
            Op::Sub(0, 0, 1),
            Op::Le(4, 0, 3),
            Op::SwitchTag(4, vec![(0, 4)], Some(8)),
            Op::Return(2),
        ],
    ));
    program.functions.push(function(
        "last",
        1,
        3,
        vec![
            Op::Builtin(1, Builtin::Length, vec![0]),
            Op::Int(2, 1),
            Op::Le(2, 1, 2),
            Op::SwitchTag(2, vec![(1, 6)], Some(4)),
            Op::Field(0, 0, 1),
            Op::Jump(0),
            Op::Field(0, 0, 0),
            Op::Return(0),
        ],
    ));
    let mut vm = Vm::new(program).unwrap();
    let list = vm.call(0, &[]).unwrap();
    assert_eq!(list.list_iter().unwrap().len(), 20_000);
    assert_eq!(vm.call(2, &[&list]).unwrap().int().unwrap(), 20_000);
}

#[test]
fn detecting_closures_in_hot_reload_values_follows_the_logical_list_slice() {
    let program = program(function(
        "init",
        0,
        3,
        vec![
            Op::Closure(0, 1, vec![]),
            Op::Int(1, 42),
            Op::List(0, vec![0, 1], None),
            Op::Field(1, 0, 1),
            Op::MakeVariant(2, 0, vec![0, 1]),
            Op::Return(2),
        ],
    ));
    let value = Vm::new(program).unwrap().call(0, &[]).unwrap();
    assert!(value.contains_closure());
    assert!(value.field(0).unwrap().contains_closure());
    assert!(!value.field(1).unwrap().contains_closure());
}

#[test]
fn list_tail_splicing_mapping_and_fold_preserve_order() {
    let mut program = program(function(
        "init",
        0,
        6,
        vec![
            Op::Int(0, 2),
            Op::Int(1, 1),
            Op::List(2, vec![0, 1], None),
            Op::Int(0, -1),
            Op::List(2, vec![0], Some(2)),
            Op::SwitchTag(2, vec![(1, 6)], None),
            Op::Field(2, 2, 1),
            Op::Int(3, 10),
            Op::Closure(4, 2, vec![3]),
            Op::Builtin(2, Builtin::Map, vec![2, 4]),
            Op::Int(3, 0),
            Op::Closure(4, 3, vec![]),
            Op::Builtin(5, Builtin::Fold, vec![2, 3, 4]),
            Op::Return(5),
        ],
    ));
    program
        .functions
        .push(function("add", 2, 2, vec![Op::Add(0, 0, 1), Op::Return(0)]));
    program.functions.push(function(
        "accumulate",
        2,
        3,
        vec![
            Op::Int(2, 10),
            Op::Mul(0, 0, 2),
            Op::Add(0, 0, 1),
            Op::Return(0),
        ],
    ));
    let mut vm = Vm::new(program).unwrap();
    assert_eq!(vm.call(0, &[]).unwrap().int().unwrap(), 131);
}

#[test]
fn any_and_all_short_circuit_before_using_later_items() {
    for (builtin, expected) in [(Builtin::Any, true), (Builtin::All, false)] {
        let mut program = program(function(
            "init",
            0,
            4,
            vec![
                Op::Int(0, 5),
                Op::Text(1, "not an integer".into()),
                Op::List(2, vec![0, 1], None),
                Op::Bool(0, expected),
                Op::Closure(3, 2, vec![0]),
                Op::Builtin(2, builtin, vec![2, 3]),
                Op::Return(2),
            ],
        ));
        program.functions.push(function(
            "predicate",
            2,
            2,
            vec![Op::IntToString(1, 1), Op::Return(0)],
        ));
        let mut vm = Vm::new(program).unwrap();
        assert!(matches!(vm.call(0, &[]).unwrap(), Value::Bool(result) if result == expected));
    }
}

#[test]
fn trim_uses_gleam_whitespace() {
    let mut vm = Vm::new(program(function(
        "init",
        0,
        1,
        vec![
            Op::Text(0, "\u{200e} \t\u{a0}x\u{a0}\n\u{200f}".into()),
            Op::Builtin(0, Builtin::Trim, vec![0]),
            Op::Return(0),
        ],
    )))
    .unwrap();
    assert_eq!(vm.call(0, &[]).unwrap().text().unwrap(), "\u{a0}x\u{a0}");
}

#[test]
fn shared_subtrees_do_not_exhaust_the_budget_on_copy() {
    let mut code = vec![Op::Int(0, 1)];
    for _ in 0..24 {
        code.push(Op::MakeVariant(0, 0, vec![0, 0]));
    }
    for _ in 0..24 {
        code.push(Op::Field(0, 0, 1));
    }
    code.push(Op::Return(0));
    let mut vm = Vm::new(program(function("shared_tree", 0, 1, code))).unwrap();
    assert_eq!(vm.call(0, &[]).unwrap().int().unwrap(), 1);
}

#[test]
fn list_nesting_is_limited_even_without_calls() {
    let mut vm = Vm::new(program(function(
        "nested",
        0,
        1,
        vec![
            Op::List(0, vec![], None),
            Op::List(0, vec![0], None),
            Op::Jump(1),
        ],
    )))
    .unwrap();
    let error = format!("{:#}", vm.call(0, &[]).unwrap_err());
    assert!(error.contains("value nesting limit exceeded"), "{error}");
}

#[test]
fn exhausted_tail_call_budget_is_shared_until_begin() {
    let mut vm = Vm::new(program(function(
        "busy",
        0,
        u16::MAX,
        vec![Op::TailCall(0, vec![])],
    )))
    .unwrap();
    let error = format!("{:#}", vm.call(0, &[]).unwrap_err());
    assert!(error.contains("execution budget exceeded"), "{error}");
    assert!(vm.same(&Value::Int(7), &Value::Int(7)).is_err());
    vm.begin();
    assert_eq!(
        vm.call(1, &[&Value::Int(7), &Value::Bool(false)])
            .unwrap()
            .int()
            .unwrap(),
        7
    );
}
