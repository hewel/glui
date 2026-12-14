use super::*;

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
