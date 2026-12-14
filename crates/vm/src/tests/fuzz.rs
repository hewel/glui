use super::{test_seed::Seed, *};

#[test]
fn fuzz_verified_closures_switches_arithmetic_and_bits() {
    let mut seed = Seed(0x127c_43d1);
    for case in 0..192 {
        let width = 1 + seed.below(64) as u32;
        let spec = BitSpec {
            kind: BitKind::Int,
            size: BitSize::Fixed(width),
            endian: if seed.below(2) == 0 {
                Endian::Big
            } else {
                Endian::Little
            },
            signed: true,
        };
        let a = ((seed.next() as i64) << 32) | seed.next() as i64;
        let b = match case % 5 {
            0 => 0,
            1 => -1,
            _ => seed.next() as i32 as i64,
        };
        let mut p = program(function(
            "init",
            0,
            3,
            vec![
                Op::Int(0, a),
                Op::Closure(1, 2, vec![0]),
                Op::Int(0, b),
                Op::Apply(2, 1, vec![0]),
                Op::BitArray(2, vec![BitSegment { value: 2, spec }]),
                Op::BitTake(2, 2, spec),
                Op::Return(2),
            ],
        ));
        p.functions.push(function(
            "calculate",
            2,
            3,
            vec![
                Op::Lt(2, 0, 1),
                Op::SwitchTag(2, vec![(1, 4)], Some(2)),
                Op::Binary(2, Binary::Rem, 0, 1),
                Op::Return(2),
                Op::Add(2, 0, 1),
                Op::Return(2),
            ],
        ));
        let mut vm = Vm::new(p).unwrap();
        let expected = if a < b {
            a.checked_add(b)
        } else {
            Some(a.checked_rem(b).unwrap_or(0))
        };
        let result = vm.call(0, &[]);
        let Some(expected) = expected else {
            assert!(format!("{:#}", result.unwrap_err()).contains("addition overflow"));
            continue;
        };
        let result = result.unwrap();
        let shift = 64 - width;
        assert_eq!(
            result.field(0).unwrap().int().unwrap(),
            expected << shift >> shift,
            "case {case}"
        );
        assert!(result.field(1).unwrap().bits().unwrap().is_empty());
    }
}

#[test]
fn fuzz_json_round_trips_and_turn_limits() {
    let mut p = program(function("init", 0, 1, vec![Op::Int(0, 0), Op::Return(0)]));
    for native in [Native::JsonParse, Native::JsonEncode] {
        p.functions.push(function(
            "json",
            1,
            1,
            vec![Op::Native(0, native, vec![0]), Op::Return(0)],
        ));
    }
    let mut vm = Vm::new(p).unwrap();
    let parse = |vm: &mut Vm, text: &str| vm.call(2, &[&Value::string(text)]).unwrap();
    let mut seed = Seed(0xe5cd_173b);
    for i in 0..256 {
        vm.begin();
        let depth = seed.below(42);
        let mut text = format!(
            "{}\"界\\n\u{1f680}e\u{301}\"{}",
            "[".repeat(depth),
            "]".repeat(depth)
        );
        if i % 2 == 0 {
            let (at, ch) = text
                .char_indices()
                .nth(seed.below(text.chars().count()))
                .unwrap();
            let token = ["", "\\", "\0", "{}", "語", "\"", "true,"][seed.below(7)];
            text.replace_range(at..at + ch.len_utf8(), token);
        }
        let result = parse(&mut vm, &text);
        let expected = serde_json::from_str::<serde_json::Value>(&text);
        if result.tag().unwrap() == 0 {
            let encoded = vm.call(3, &[result.field(0).unwrap()]).unwrap();
            assert_eq!(
                serde_json::from_str::<serde_json::Value>(encoded.text().unwrap()).unwrap(),
                expected.unwrap()
            );
            assert!(2 * depth + 1 < crate::RECURSIVE_DEPTH_LIMIT);
        } else if expected.is_ok() {
            assert!(2 * depth + 1 >= crate::RECURSIVE_DEPTH_LIMIT, "{text}");
        }
    }
    vm.begin();
    // Even malformed sources consume their full byte allowance.
    let chunk = "!".repeat(crate::JSON_BYTE_LIMIT / 8);
    for _ in 0..8 {
        assert_eq!(parse(&mut vm, &chunk).tag().unwrap(), 1);
    }
    assert!(
        parse(&mut vm, "0")
            .field(0)
            .unwrap()
            .text()
            .unwrap()
            .contains("budget")
    );
    vm.begin();
    assert_eq!(parse(&mut vm, "0").tag().unwrap(), 0);
    let oversized =
        Value::variant(4, vec![Value::string("x".repeat(crate::exec::WORK_LIMIT))]).unwrap();
    let err = vm.call(3, &[&oversized]).unwrap_err();
    assert!(format!("{err:#}").contains("execution budget exceeded"));
}

#[test]
fn fuzz_calls_spend_exactly_one_shared_turn() {
    // A frame costs one unit per register and one per executed instruction.
    // Vary the frame sizes, leaving exactly enough for one final identity call.
    let mut seed = Seed(0x9152_0dfc);
    let mut p = program(function("init", 0, 1, vec![Op::Int(0, 0), Op::Return(0)]));
    let mut remaining = crate::exec::WORK_LIMIT - 3;
    while remaining > 0 {
        let cost = if remaining > 60_000 {
            20_000 + seed.below(30_000)
        } else {
            remaining
        };
        p.functions.push(function(
            "identity",
            1,
            (cost - 1) as u16,
            vec![Op::Return(0)],
        ));
        remaining -= cost;
    }
    let end = p.functions.len() as u16;
    let mut vm = Vm::new(p).unwrap();
    let input = Value::Int(42);
    for id in 2..end {
        assert_eq!(vm.call(id, &[&input]).unwrap().int().unwrap(), 42);
    }
    let args = [&input, &input];
    assert_eq!(vm.call(1, &args).unwrap().int().unwrap(), 42);
    let err = vm.call(1, &args).unwrap_err();
    assert!(format!("{err:#}").contains("execution budget exceeded"));
    vm.begin();
    assert_eq!(vm.call(1, &args).unwrap().int().unwrap(), 42);
}

#[test]
fn fuzz_depth_boundaries_and_deep_value_lifetimes() {
    let mut seed = Seed(0xd7a1_253b);
    let mut p = program(function("init", 0, 1, vec![Op::Int(0, 0), Op::Return(0)]));
    p.functions.push(function(
        "descend",
        1,
        3,
        vec![
            Op::Int(1, 0),
            Op::Le(2, 0, 1),
            Op::SwitchTag(2, vec![(1, 6)], Some(3)),
            Op::Int(1, 1),
            Op::Sub(0, 0, 1),
            Op::Call(0, 2, vec![0]),
            Op::Return(0),
        ],
    ));
    let mut vm = Vm::new(p).unwrap();
    for _ in 0..48 {
        vm.begin();
        let calls = 60 + seed.below(8);
        let result = vm.call(2, &[&Value::Int(calls as i64)]);
        if calls < 64 {
            assert_eq!(result.unwrap().int().unwrap(), 0);
        } else {
            assert!(format!("{:#}", result.unwrap_err()).contains("call depth limit exceeded"));
        }
        let depth = crate::VALUE_DEPTH_LIMIT - seed.below(32);
        let shape: Vec<_> = (0..depth).map(|_| seed.next() as u16).collect();
        let tree = |leaf| {
            shape.iter().fold(Value::Int(leaf), |child, &tag| {
                if tag % 2 == 0 {
                    Value::sequence(vec![child])
                } else {
                    Value::variant(tag, vec![child])
                }
                .unwrap()
            })
        };
        let left = tree(0);
        assert!(vm.same(&left, &tree(0)).unwrap());
        assert!(!vm.same(&left, &tree(1)).unwrap());
        assert_eq!(vm.same_bounded(&left, &tree(0), depth / 2), None);
    }
}
