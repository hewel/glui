//! Run lowered IR through the production compiler pass and the verifying VM,
//! without building or downloading the Gleam frontend.
#[path = "../../../compiler/lower/opt.rs"]
mod opt;
#[path = "../../../compiler/lower/registers.rs"]
mod registers;

use glui_bytecode::{
    Binary, BitKind, BitSegment, BitSize, BitSpec, Endian, Function, Op, Program, Slot,
};
use glui_vm::{Value, Vm};

fn function(name: &str, arity: u16, registers: u16, code: Vec<Op>) -> Function {
    Function {
        name: name.into(),
        arity,
        registers,
        code,
        locations: vec![],
    }
}

fn program(functions: Vec<Function>) -> Program {
    Program {
        init: 0,
        update: 1,
        slots: vec![],
        subscriptions: None,
        effects: false,
        model_schema: String::new(),
        functions,
    }
}

#[test]
fn optimized_program_preserves_calls_patterns_and_bit_operands() {
    let mut program = program(vec![
        function(
            "init",
            0,
            8,
            vec![
                Op::Int(0, 6),
                Op::Int(1, 7),
                Op::Call(2, 2, vec![0, 1]),
                Op::Int(3, 0),
                Op::Binary(4, Binary::Div, 2, 3),
                Op::Eq(5, 4, 3),
                Op::SwitchTag(5, vec![(1, 8)], Some(7)),
                Op::Panic("unreachable".into()),
                Op::IntToString(6, 2),
                Op::Return(6),
            ],
        ),
        function(
            "update",
            2,
            10,
            vec![
                Op::SwitchTag(1, vec![(1, 1)], Some(4)),
                Op::Int(2, 2),
                Op::Add(3, 0, 2),
                Op::Jump(6),
                Op::Int(4, 1),
                Op::Sub(3, 0, 4),
                Op::Int(5, 8),
                Op::BitArray(
                    6,
                    vec![BitSegment {
                        value: 3,
                        spec: BitSpec {
                            kind: BitKind::Int,
                            size: BitSize::Dynamic(5, 1),
                            endian: Endian::Big,
                            signed: false,
                        },
                    }],
                ),
                Op::Return(6),
            ],
        ),
        function("mul", 2, 3, vec![Op::Mul(2, 0, 1), Op::Return(2)]),
        function("slot", 1, 1, vec![Op::Return(0)]),
        function("binding", 2, 2, vec![Op::Return(1)]),
    ]);
    program.slots.push(Slot {
        function: 3,
        reads: None,
        owner: 0,
        inputs: vec![],
        kind: glui_bytecode::SlotKind::Derived,
    });
    program.slots.push(Slot {
        function: 4,
        reads: Some(vec![]),
        owner: 0,
        inputs: vec![glui_bytecode::SlotInput::Derived(0)],
        kind: glui_bytecode::SlotKind::Binding,
    });
    opt::program(&mut program);
    // Protect the optimization goal, not exact op counts or register numbers.
    assert!(program.functions.iter().all(|f| f.name != "mul"));
    assert!(
        !program.functions[0]
            .code
            .iter()
            .any(|op| matches!(op, Op::Mul(..) | Op::Panic(..)))
    );
    assert!(program.functions[1].registers < 10);

    let mut vm = Vm::new(program).unwrap();
    assert_eq!(vm.call(0, &[]).unwrap().text().unwrap(), "42");
    for (message, expected) in [(true, 102), (false, 99)] {
        let output = vm
            .call(1, &[&Value::Int(100), &Value::Bool(message)])
            .unwrap();
        assert_eq!(output.bits().unwrap().bytes().unwrap(), &[expected]);
    }
    let output = vm
        .call(vm.program().slots[0].function, &[&Value::Int(42)])
        .unwrap();
    let bound = vm
        .call(vm.program().slots[1].function, &[&Value::Int(0), &output])
        .unwrap();
    assert_eq!(bound.int().unwrap(), 42);
}

#[test]
fn inlined_unused_arithmetic_still_traps_at_its_original_source() {
    let mut callee = function(
        "increment",
        1,
        3,
        vec![Op::Int(1, 1), Op::Add(2, 0, 1), Op::Return(2)],
    );
    callee.locations = vec![
        (0, "increment.gleam:3".into()),
        (1, "increment.gleam:4".into()),
    ];
    let mut update = function("update", 2, 3, vec![Op::Call(2, 2, vec![0]), Op::Return(1)]);
    update.locations = vec![(0, "app.gleam:10".into()), (1, "app.gleam:11".into())];
    let mut program = program(vec![
        function("init", 0, 1, vec![Op::Int(0, 0), Op::Return(0)]),
        update,
        callee,
    ]);
    opt::program(&mut program);
    let mut vm = Vm::new(program).unwrap();
    assert_eq!(
        vm.call(1, &[&Value::Int(5), &Value::Int(4)])
            .unwrap()
            .int()
            .unwrap(),
        4
    );
    let error = vm
        .call(1, &[&Value::Int(i64::MAX), &Value::Int(4)])
        .unwrap_err();
    let message = format!("{error:#}");
    assert!(
        message.contains("increment.gleam:4") && message.contains("integer addition overflow"),
        "{message}"
    );
}

#[test]
fn duplicate_constants_keep_values_across_a_join_and_closure_capture() {
    let mut program = program(vec![
        function("init", 0, 1, vec![Op::Int(0, 0), Op::Return(0)]),
        function(
            "update",
            2,
            7,
            vec![
                Op::Text(2, "left".into()),
                Op::Text(3, "left".into()),
                Op::SwitchTag(1, vec![(1, 3)], Some(5)),
                Op::Move(4, 2),
                Op::Jump(7),
                Op::Text(5, "right".into()),
                Op::Move(4, 5),
                Op::Closure(6, 2, vec![4, 3]),
                Op::Return(6),
            ],
        ),
        function("join", 2, 3, vec![Op::Concat(2, 0, 1), Op::Return(2)]),
    ]);
    opt::program(&mut program);
    let mut vm = Vm::new(program).unwrap();
    for (message, expected) in [(true, "leftleft"), (false, "rightleft")] {
        let closure = vm
            .call(1, &[&Value::Int(0), &Value::Bool(message)])
            .unwrap();
        assert_eq!(vm.apply(&closure, &[]).unwrap().text().unwrap(), expected);
    }
}

/// Run with `cargo test --locked -p glui-vm --test compiler_optimizer vm_primitives_microbench -- --ignored --nocapture`.
#[test]
#[ignore = "manual elapsed-time measurement, not a timing assertion"]
fn vm_primitives_microbench() {
    use std::{hint::black_box, time::Instant};
    let baseline = program(vec![
        function("init", 0, 1, vec![Op::Int(0, 0), Op::Return(0)]),
        function(
            "update",
            2,
            6,
            vec![
                Op::Int(2, 3),
                Op::Int(3, 7),
                Op::Mul(4, 2, 3),
                Op::Call(5, 2, vec![0, 4]),
                Op::Return(5),
            ],
        ),
        function("add", 2, 3, vec![Op::Add(2, 0, 1), Op::Return(2)]),
    ]);
    let mut optimized = baseline.clone();
    opt::program(&mut optimized);
    const ITERATIONS: i64 = 20_000;
    for (label, program) in [("baseline", baseline), ("optimized", optimized)] {
        let mut vm = Vm::new(program).unwrap();
        let start = Instant::now();
        let mut total = 0;
        for input in 0..ITERATIONS {
            let result = vm
                .call(1, &[&Value::Int(black_box(input)), &Value::Bool(false)])
                .unwrap();
            total += black_box(result).int().unwrap();
        }
        assert_eq!(total, ITERATIONS * (ITERATIONS - 1) / 2 + 21 * ITERATIONS);
        eprintln!(
            "{label}: {:.1} ns/call",
            start.elapsed().as_secs_f64() * 1e9 / ITERATIONS as f64
        );
    }
}
