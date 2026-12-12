use super::{Value, Vm};
use ui_bytecode::{Builtin, Function, Op, Program, Slot};

fn function(name: &str, arity: u16, registers: u16, code: Vec<Op>) -> Function {
    Function {
        name: name.into(),
        arity,
        registers,
        code,
    }
}

fn program(init: Function) -> Program {
    Program {
        functions: vec![init, function("update", 2, 2, vec![Op::Return(0)])],
        init: 0,
        update: 1,
        slots: vec![],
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
