use super::*;

#[test]
fn stable_sort_keeps_equal_keys_in_input_order_and_propagates_comparison_errors() {
    let mut p = program(function(
        "init",
        0,
        1,
        vec![Op::Closure(0, 2, vec![]), Op::Return(0)],
    ));
    p.functions.push(function(
        "sort",
        1,
        2,
        vec![
            Op::Closure(1, 3, vec![]),
            Op::Builtin(0, Builtin::Sort, vec![0, 1]),
            Op::Return(0),
        ],
    ));
    p.functions.push(function(
        "by_key",
        2,
        3,
        vec![
            Op::Field(0, 0, 0),
            Op::Field(1, 1, 0),
            Op::Le(2, 0, 1),
            Op::SwitchTag(2, vec![(1, 6)], Some(4)),
            Op::MakeVariant(2, 2, vec![]),
            Op::Return(2),
            Op::Lt(2, 0, 1),
            Op::SwitchTag(2, vec![(1, 10)], Some(8)),
            Op::MakeVariant(2, 1, vec![]),
            Op::Return(2),
            Op::MakeVariant(2, 0, vec![]),
            Op::Return(2),
        ],
    ));
    let mut vm = Vm::new(p).unwrap();
    let sort = vm.call(0, &[]).unwrap();
    let items = [3, 2, 2, 1, 3, 2, 3, 0, 3];
    let rows = Value::sequence(
        items
            .into_iter()
            .enumerate()
            .map(|(i, key)| Value::variant(0, vec![Value::Int(key), Value::Int(i as i64)]).unwrap())
            .collect(),
    )
    .unwrap();
    let ordered = vm.apply(&sort, &[&rows]).unwrap();
    let positions = ordered
        .list_iter()
        .unwrap()
        .map(|row| row.field(1).unwrap().int().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(positions, [7, 3, 1, 2, 5, 0, 4, 6, 8]);
    let invalid = Value::sequence(vec![Value::Int(1), Value::Int(2)]).unwrap();
    let error = vm.apply(&sort, &[&invalid]).unwrap_err();
    assert!(format!("{error:#}").contains("by_key"));
}

#[test]
fn projected_integer_sort_is_stable_and_fits_a_large_list_in_one_turn() {
    let mut p = program(function("init", 0, 1, vec![Op::Int(0, 0), Op::Return(0)]));
    p.functions.push(function(
        "sort",
        1,
        2,
        vec![
            Op::Closure(1, 3, vec![]),
            Op::Builtin(0, Builtin::Sort, vec![0, 1]),
            Op::Return(0),
        ],
    ));
    p.functions.push(function(
        "descending",
        2,
        2,
        vec![
            Op::Call(1, 4, vec![1]),
            Op::Call(0, 4, vec![0]),
            Op::Builtin(0, Builtin::IntCompare, vec![1, 0]),
            Op::Return(0),
        ],
    ));
    p.functions.push(function(
        "key",
        1,
        2,
        vec![
            Op::Int(1, 131),
            Op::Binary(0, Binary::Rem, 0, 1),
            Op::Return(0),
        ],
    ));
    let mut vm = Vm::new(p).unwrap();
    let input = Value::sequence((0..10_000).map(Value::Int).collect()).unwrap();
    let sorted = vm.call(2, &[&input]).unwrap();
    let mut expected: Vec<_> = (0..10_000).collect();
    expected.sort_by_key(|x| std::cmp::Reverse(x % 131));
    assert!(
        sorted
            .list_iter()
            .unwrap()
            .map(|x| x.int().unwrap())
            .eq(expected)
    );
}

#[test]
fn projected_sort_skips_singletons_and_stops_at_the_first_failing_projection() {
    let mut p = program(function("init", 0, 1, vec![Op::Int(0, 0), Op::Return(0)]));
    p.functions.push(function(
        "sort",
        1,
        2,
        vec![
            Op::Closure(1, 3, vec![]),
            Op::Builtin(0, Builtin::Sort, vec![0, 1]),
            Op::Return(0),
        ],
    ));
    p.functions.push(function(
        "by_key",
        2,
        2,
        vec![
            Op::Call(1, 4, vec![1]),
            Op::Call(0, 4, vec![0]),
            Op::Builtin(0, Builtin::IntCompare, vec![1, 0]),
            Op::Return(0),
        ],
    ));
    p.functions.push(function(
        "double",
        1,
        1,
        vec![Op::Add(0, 0, 0), Op::Return(0)],
    ));
    let mut vm = Vm::new(p).unwrap();
    let singleton = Value::sequence(vec![Value::Int(i64::MAX)]).unwrap();
    assert_eq!(
        vm.call(2, &[&singleton])
            .unwrap()
            .list_iter()
            .unwrap()
            .next()
            .unwrap()
            .int()
            .unwrap(),
        i64::MAX
    );
    let pair = Value::sequence(vec![Value::Bool(false), Value::Int(i64::MAX)]).unwrap();
    let error = format!("{:#}", vm.call(2, &[&pair]).unwrap_err());
    assert!(
        error.contains("integer addition overflow")
            && error.contains("by_key")
            && error.contains("double"),
        "{error}"
    );
}

#[test]
fn integer_comparator_with_overwritten_second_argument_keeps_its_semantics() {
    let mut p = program(function("init", 0, 1, vec![Op::Int(0, 0), Op::Return(0)]));
    p.functions.push(function(
        "sort",
        1,
        2,
        vec![
            Op::Closure(1, 3, vec![]),
            Op::Builtin(0, Builtin::Sort, vec![0, 1]),
            Op::Return(0),
        ],
    ));
    p.functions.push(function(
        "compare_nested",
        2,
        2,
        vec![
            Op::Field(1, 0, 0),
            Op::Field(0, 1, 0),
            Op::Builtin(0, Builtin::IntCompare, vec![1, 0]),
            Op::Return(0),
        ],
    ));
    let mut vm = Vm::new(p).unwrap();
    let row = |key| Value::variant(0, vec![Value::Int(key)]).unwrap();
    let items = Value::sequence(vec![row(2), row(1)]).unwrap();
    let error = vm.call(2, &[&items]).unwrap_err();
    assert!(format!("{error:#}").contains("compare_nested"));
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
fn persistent_dictionary_map_and_delete_do_not_modify_the_original() {
    let mut program = program(function(
        "init",
        0,
        4,
        vec![
            Op::Native(0, Native::DictNew, vec![]),
            Op::Int(1, 3),
            Op::Int(2, 10),
            Op::Native(0, Native::DictInsert, vec![1, 2, 0]),
            Op::Int(3, 5),
            Op::Native(0, Native::DictInsert, vec![3, 2, 0]),
            Op::Return(0),
        ],
    ));
    program.functions[1] = function(
        "update",
        2,
        4,
        vec![
            Op::Closure(2, 2, vec![1]),
            Op::Native(2, Native::DictMap, vec![2, 0]),
            Op::Int(3, 3),
            Op::Native(2, Native::DictDelete, vec![3, 2]),
            Op::Return(2),
        ],
    );
    program.functions.push(function(
        "map_entry",
        3,
        4,
        vec![Op::Mul(3, 0, 1), Op::Add(3, 3, 2), Op::Return(3)],
    ));
    program.functions.push(function(
        "lookup",
        2,
        2,
        vec![Op::Native(0, Native::DictGet, vec![0, 1]), Op::Return(0)],
    ));
    let mut vm = Vm::new(program).unwrap();
    let original = vm.call(0, &[]).unwrap();
    let mapped = vm.call(1, &[&original, &Value::Int(2)]).unwrap();
    let mut lookup = |dict, key| vm.call(3, &[dict, &Value::Int(key)]).unwrap();
    assert_eq!(lookup(&original, 3).field(0).unwrap().int().unwrap(), 10);
    assert_eq!(lookup(&original, 5).field(0).unwrap().int().unwrap(), 10);
    assert_eq!(lookup(&mapped, 3).tag().unwrap(), 1);
    assert_eq!(lookup(&mapped, 5).field(0).unwrap().int().unwrap(), 20);
}

#[test]
fn retained_list_iteration_counts_prefixes_hidden_by_splices() {
    let mut program = program(function(
        "init",
        0,
        3,
        vec![
            Op::Text(0, "discarded but retained".into()),
            Op::Int(1, 9),
            Op::List(2, vec![0, 1], None),
            Op::Field(2, 2, 1),
            Op::Return(2),
        ],
    ));
    program.functions[1].code = vec![Op::List(1, vec![1], Some(0)), Op::Return(1)];
    let mut vm = Vm::new(program).unwrap();
    let tail = vm.call(0, &[]).unwrap();
    let list = vm.call(1, &[&tail, &Value::Int(4)]).unwrap();
    assert_eq!(
        list.list_iter()
            .unwrap()
            .map(|v| v.int().unwrap())
            .collect::<Vec<_>>(),
        [4, 9]
    );
    assert!(
        list.retained_list_iter()
            .unwrap()
            .any(|v| v.text().ok() == Some("discarded but retained"))
    );
}

#[test]
fn dictionary_reuse_checks_stored_keys_and_values_without_changing_gleam_equality() {
    let mut program = program(function("init", 0, 1, vec![Op::Int(0, 0), Op::Return(0)]));
    program.functions[1].code = vec![Op::Eq(0, 0, 1), Op::Return(0)];
    program.functions.extend([
        function(
            "dict",
            2,
            4,
            vec![
                Op::Native(2, Native::DictNew, vec![]),
                Op::Native(2, Native::DictInsert, vec![0, 1, 2]),
                Op::Int(3, 15),
                Op::Native(2, Native::DictInsert, vec![3, 3, 2]),
                Op::Return(2),
            ],
        ),
        function(
            "get",
            2,
            2,
            vec![Op::Native(0, Native::DictGet, vec![0, 1]), Op::Return(0)],
        ),
    ]);
    let mut vm = Vm::new(program).unwrap();
    let positive = Value::Float(0.0);
    let negative = Value::Float(-0.0);
    let a = vm.call(2, &[&positive, &positive]).unwrap();
    let b = vm.call(2, &[&negative, &positive]).unwrap();
    let c = vm.call(2, &[&positive, &negative]).unwrap();
    assert!(matches!(vm.call(1, &[&a, &b]).unwrap(), Value::Bool(true)));
    assert!(matches!(vm.call(1, &[&a, &c]).unwrap(), Value::Bool(true)));
    assert!(!vm.same(&a, &b).unwrap());
    assert!(!vm.same(&a, &c).unwrap());
    let identical = vm.call(2, &[&positive, &positive]).unwrap();
    assert!(vm.same(&a, &identical).unwrap());
    let lookup = vm.call(3, &[&b, &positive]).unwrap();
    assert_eq!(
        lookup.field(0).unwrap().float().unwrap().to_bits(),
        0.0_f64.to_bits()
    );
}
