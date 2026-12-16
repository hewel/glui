use super::*;

#[test]
fn self_tail_calls_charge_the_frame_at_the_call_site_before_restarting() {
    let mut p = program(function("init", 0, 1, vec![Op::Int(0, 0), Op::Return(0)]));
    p.functions.push(function(
        "collect",
        3,
        5,
        vec![
            Op::SwitchTag(0, vec![(0, 5)], Some(1)),
            Op::Field(3, 0, 0),
            Op::Field(4, 0, 1),
            Op::List(3, vec![3], Some(2)),
            Op::TailCall(2, vec![4, 1, 3]),
            Op::Return(2),
        ],
    ));
    let mut vm = Vm::new(p).unwrap();
    let items = Value::sequence(vec![Value::Int(1), Value::Int(2)]).unwrap();
    let empty = Value::sequence(vec![]).unwrap();
    let args = [&items, &Value::Bool(true), &empty];
    // Each nonempty step costs 5 registers, 5 ops, one tag and one list item.
    for (work, pc) in [(16, 4), (17, 0), (31, 5)] {
        vm.execution.swap_allowance(work);
        let err = vm.call(2, &args).unwrap_err();
        assert_eq!(
            format!("{err:#}"),
            format!(
                "in bytecode function `collect` (instruction {pc}): bytecode execution budget exceeded"
            )
        );
    }
    vm.execution.swap_allowance(32);
    let result = vm.call(2, &args).unwrap();
    assert_eq!(
        result
            .list_iter()
            .unwrap()
            .map(|v| v.int().unwrap())
            .collect::<Vec<_>>(),
        [2, 1]
    );
    assert_eq!(vm.execution.swap_allowance(0), 0);
}

#[test]
fn wide_self_tail_copy_preserves_duplicate_sources() {
    let mut p = program(function("init", 0, 1, vec![Op::Int(0, 0), Op::Return(0)]));
    p.functions.push(function(
        "wide",
        9,
        9,
        vec![
            Op::SwitchTag(0, vec![(0, 3)], Some(1)),
            Op::Bool(0, false),
            Op::TailCall(2, vec![0, 8, 1, 1, 4, 5, 6, 7, 2]),
            Op::MakeVariant(0, 0, vec![1, 2, 3, 8]),
            Op::Return(0),
        ],
    ));
    let mut vm = Vm::new(p).unwrap();
    let mut args: [Value; 9] = std::array::from_fn(|i| Value::Int(i as i64));
    args[0] = Value::Bool(true);
    let result = vm.call(2, &args.each_ref()).unwrap();
    assert_eq!(
        (0..4)
            .map(|i| result.field(i).unwrap().int().unwrap())
            .collect::<Vec<_>>(),
        [8, 1, 1, 2]
    );
}

#[test]
fn leaf_calls_match_full_frames_at_work_depth_and_overflow_boundaries() {
    let mut p = program(function("init", 0, 1, vec![Op::Int(0, 0), Op::Return(0)]));
    p.functions.push(function(
        "caller",
        1,
        1,
        vec![Op::Call(0, 3, vec![0]), Op::Return(0)],
    ));
    p.functions.push(function(
        "inc",
        1,
        2,
        vec![Op::Int(1, 1), Op::Add(0, 0, 1), Op::Return(0)],
    ));
    let mut vm = Vm::new(p).unwrap();
    let limit = crate::exec::CALL_DEPTH_LIMIT;
    for (input, depth, work) in [
        (41, limit - 1, 5),
        (i64::MAX, 1, 5),
        (0, limit, 5),
        (0, 1, 1),
        (0, 1, 3),
    ] {
        let arg = Value::Int(input);
        vm.execution.swap_allowance(work);
        let full = vm
            .execution
            .call(&vm.program, 3, &[], std::iter::once(&arg), depth);
        let remaining = vm
            .execution
            .swap_allowance(work + 2 + usize::from(full.is_ok()));
        let nested = vm
            .execution
            .call(&vm.program, 2, &[], std::iter::once(&arg), depth - 1);
        assert_eq!(vm.execution.swap_allowance(0), remaining);
        match full {
            Ok(value) => {
                assert_eq!(value.int().unwrap(), 42);
                assert_eq!(nested.unwrap().int().unwrap(), 42);
            }
            Err(err) => assert_eq!(
                format!("{:#}", nested.unwrap_err()),
                format!("in bytecode function `caller` (instruction 0): {err:#}")
            ),
        }
    }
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

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn full_depth_values_compare_clone_and_drop_on_a_small_stack() {
    std::thread::Builder::new()
        .stack_size(256 * 1024)
        .spawn(|| {
            let mut p = program(function("init", 0, 1, vec![Op::Int(0, 0), Op::Return(0)]));
            p.functions.push(function(
                "equal",
                2,
                2,
                vec![Op::Eq(0, 0, 1), Op::Return(0)],
            ));
            let mut vm = Vm::new(p).unwrap();
            let nested = |leaf| {
                (0..crate::VALUE_DEPTH_LIMIT).fold(Value::Int(leaf), |child, level| {
                    match level % 3 {
                        0 => Value::sequence(vec![child]),
                        1 => Value::variant(0, vec![child, Value::Int(1)]),
                        _ => Value::sequence(vec![child, Value::Int(2)]),
                    }
                    .unwrap()
                })
            };
            let left = nested(1);
            let right = nested(1);
            assert!(vm.same(&left.clone(), &right).unwrap());
            assert!(vm.call(2, &[&left, &right]).unwrap().bool().unwrap());
            assert!(!vm.same(&left, &nested(2)).unwrap());
            assert!(Value::variant(0, vec![left]).is_err());
        })
        .unwrap()
        .join()
        .unwrap();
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
fn call_depth_errors_leave_the_vm_reusable() {
    let mut recursive = function(
        "non_tail",
        0,
        1,
        vec![Op::Call(0, 0, vec![]), Op::Return(0)],
    );
    recursive.locations = vec![(0, "recursive.gleam:8".into())];
    let mut vm = Vm::new(program(recursive)).unwrap();
    let error = format!("{:#}", vm.call(0, &[]).unwrap_err());
    assert!(error.contains("recursive.gleam:8"));
    assert!(
        error.ends_with("bytecode call depth limit exceeded"),
        "{error}"
    );
    vm.begin();
    assert_eq!(
        vm.call(1, &[&Value::Int(21), &Value::Bool(false)])
            .unwrap()
            .int()
            .unwrap(),
        21
    );
}

#[test]
fn tail_apply_rebinds_a_capture_and_swapped_registers() {
    let mut program = program(function("init", 0, 1, vec![Op::Int(0, 0), Op::Return(0)]));
    program.functions[1] = function(
        "update",
        2,
        3,
        vec![Op::Closure(2, 2, vec![0]), Op::TailApply(2, vec![1, 0])],
    );
    program.functions.push(function(
        "compose",
        3,
        4,
        vec![
            Op::Int(3, 100),
            Op::Mul(3, 0, 3),
            Op::Add(3, 3, 1),
            Op::Add(3, 3, 2),
            Op::Return(3),
        ],
    ));
    let mut vm = Vm::new(program).unwrap();
    for (a, b) in [(3, 17), (2, 9)] {
        assert_eq!(
            vm.call(1, &[&Value::Int(a), &Value::Int(b)])
                .unwrap()
                .int()
                .unwrap(),
            a * 101 + b,
        );
    }
}

#[test]
fn ui_reuse_distinguishes_signed_zero_inside_a_captured_model() {
    let mut program = program(function("init", 0, 1, vec![Op::Int(0, 0), Op::Return(0)]));
    program.functions[1].code = vec![Op::Eq(0, 0, 1), Op::Return(0)];
    program.functions.extend([
        function(
            "renderer",
            1,
            2,
            vec![Op::Closure(1, 3, vec![0]), Op::Return(1)],
        ),
        function(
            "render",
            1,
            1,
            vec![
                Op::Field(0, 0, 0),
                Op::Field(0, 0, 0),
                Op::Native(0, Native::FloatToString, vec![0]),
                Op::Return(0),
            ],
        ),
    ]);
    let mut vm = Vm::new(program).unwrap();
    let capture = |vm: &mut Vm, value| {
        let model =
            Value::variant(0, vec![Value::sequence(vec![Value::Float(value)]).unwrap()]).unwrap();
        vm.call(2, &[&model]).unwrap()
    };
    let positive = capture(&mut vm, 0.0);
    let negative = capture(&mut vm, -0.0);
    assert_eq!(vm.apply(&positive, &[]).unwrap().text().unwrap(), "0.0");
    assert_eq!(vm.apply(&negative, &[]).unwrap().text().unwrap(), "-0.0");
    assert!(!vm.same(&positive, &negative).unwrap());
    assert!(matches!(
        vm.call(1, &[&positive, &negative]).unwrap(),
        Value::Bool(true)
    ));
}

#[test]
fn json_decoding_is_bounded_separately_from_user_work() {
    let mut p = program(function("init", 0, 1, vec![Op::Int(0, 0), Op::Return(0)]));
    p.functions[1].code = vec![Op::Native(0, Native::JsonParse, vec![0]), Op::Return(0)];
    let mut vm = Vm::new(p).unwrap();
    let parse = |vm: &mut Vm, input: String| {
        vm.call(1, &[&Value::string(input), &Value::Int(0)])
            .unwrap()
    };
    let ample_work = |vm: &mut Vm| {
        let text = || Value::string("x".repeat(990_000));
        assert!(vm.same(&text(), &text()).unwrap());
    };
    let row = format!(r#"{{"id":42,"body":"{}"}}"#, "x".repeat(1024));
    let result = parse(&mut vm, format!("[{}]", vec![row.as_str(); 1024].join(",")));
    assert_eq!(result.tag().unwrap(), 0);
    let rows = result.field(0).unwrap().field(0).unwrap().list().unwrap();
    assert_eq!(rows.len(), 1024);
    assert_eq!(
        rows[1023].field(0).unwrap().list().unwrap()[0]
            .field(1)
            .unwrap()
            .field(0)
            .unwrap()
            .text()
            .unwrap()
            .len(),
        1024
    );
    ample_work(&mut vm);

    vm.begin();
    let max = format!("\"{}\"", "x".repeat(crate::JSON_BYTE_LIMIT - 2));
    assert_eq!(parse(&mut vm, max).tag().unwrap(), 0);
    assert_eq!(parse(&mut vm, "0".into()).tag().unwrap(), 1);
    ample_work(&mut vm);
    for input in [
        format!("{}0{}", "[".repeat(64), "]".repeat(64)),
        format!("\"{}\"", "x".repeat(crate::JSON_BYTE_LIMIT - 1)),
        format!("[{}0]", "0,".repeat(131_072)),
        r#"{"a":1,}"#.into(),
    ] {
        vm.begin();
        let result = parse(&mut vm, input);
        assert_eq!(result.tag().unwrap(), 1);
        assert!(!result.field(0).unwrap().text().unwrap().is_empty());
        ample_work(&mut vm);
    }
}

#[test]
fn deferred_rows_share_a_finite_turn_without_spending_the_event_budget() {
    let mut p = program(function(
        "init",
        0,
        1,
        vec![Op::Closure(0, 2, vec![]), Op::Return(0)],
    ));
    p.functions.push(function(
        "row",
        0,
        4096,
        vec![Op::Int(0, 42), Op::Return(0)],
    ));
    let mut vm = Vm::new(p).unwrap();
    let row = vm.call(0, &[]).unwrap();
    // Together these rows cost more than a single call can spend.
    for _ in 0..256 {
        assert_eq!(vm.render_row(&row).unwrap().int().unwrap(), 42);
    }
    let err = (0..1024).find_map(|_| vm.render_row(&row).err()).unwrap();
    assert!(format!("{err:#}").contains("execution budget exceeded"));
    assert!(vm.same(&Value::Int(42), &Value::Int(42)).unwrap());
    vm.begin();
    assert_eq!(vm.render_row(&row).unwrap().int().unwrap(), 42);
}

#[test]
fn calls_and_slots_share_one_row_cap() {
    let mut p = program(function("init", 0, 1, vec![Op::Int(0, 0), Op::Return(0)]));
    p.functions
        .push(function("slot", 1, 4096, vec![Op::Return(0)]));
    p.slots.push(Slot {
        function: 2,
        reads: None,
        owner: 0,
        inputs: vec![],
        kind: SlotKind::Binding,
    });
    let mut vm = Vm::new(p).unwrap();
    let model = Value::Int(42);
    let err = vm
        .with_row_budget(|vm| {
            // Each invocation pays for the frame and one return instruction.
            for _ in 0..crate::exec::WORK_LIMIT / 4097 {
                vm.call_slot(0, &model, |_| unreachable!())?;
            }
            vm.call(2, &[&model])
        })
        .unwrap_err();
    assert!(format!("{err:#}").contains("execution budget exceeded"));
    assert_eq!(vm.row_work, crate::ROW_WORK_LIMIT - crate::exec::WORK_LIMIT);
}

#[test]
fn row_trap_charges_spent_work_and_restores_ordinary_allowance() {
    let mut vm = Vm::new(program(function(
        "fail",
        0,
        1,
        vec![Op::Panic("row trap".into())],
    )))
    .unwrap();
    vm.execution.swap_allowance(17);
    let err = vm
        .with_row_budget(|vm| {
            vm.call(1, &[&Value::Int(1), &Value::Int(2)])?;
            vm.call(0, &[])
        })
        .unwrap_err();
    assert!(format!("{err:#}").contains("row trap"));
    assert_eq!(vm.execution.remaining(), 17);
    // Both frames, two instructions, and the panic message.
    assert_eq!(vm.row_work, crate::ROW_WORK_LIMIT - 5 - "row trap".len());
}

#[test]
fn nested_rows_settle_once_and_resume_with_only_available_work() {
    let mut vm = Vm::new(program(function(
        "init",
        0,
        1,
        vec![Op::Int(0, 42), Op::Return(0)],
    )))
    .unwrap();
    vm.execution.swap_allowance(19);
    vm.with_row_budget(|vm| {
        vm.call(0, &[])?;
        vm.with_row_budget(|vm| {
            assert_eq!(vm.execution.remaining(), crate::exec::WORK_LIMIT);
            vm.call(0, &[])
        })?;
        assert_eq!(vm.execution.remaining(), crate::exec::WORK_LIMIT - 3);
        vm.call(0, &[])
    })
    .unwrap();
    assert_eq!(vm.row_work, crate::ROW_WORK_LIMIT - 9);
    assert_eq!(vm.execution.remaining(), 19);

    vm.row_work = 10;
    vm.with_row_budget(|vm| {
        vm.call(0, &[])?;
        vm.with_row_budget(|vm| {
            assert_eq!(vm.execution.remaining(), 7);
            vm.call(0, &[])
        })?;
        assert_eq!(vm.execution.remaining(), 4);
        vm.call(0, &[])
    })
    .unwrap();
    assert_eq!(vm.row_work, 1);
    assert_eq!(vm.execution.remaining(), 19);
    let err = vm
        .with_row_budget(|vm| vm.with_row_budget(|vm| vm.call(0, &[])))
        .unwrap_err();
    assert!(format!("{err:#}").contains("execution budget exceeded"));
    assert_eq!(vm.row_work, 0);
    assert_eq!(vm.execution.remaining(), 19);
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
