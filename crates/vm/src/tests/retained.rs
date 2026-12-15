use super::*;
use crate::Sequence;

#[cfg(target_pointer_width = "64")]
#[test]
fn value_fits_two_words() {
    assert_eq!(size_of::<Value>(), 16);
}

#[test]
fn weak_identity_tracks_the_exact_live_suffix() {
    let pair = || Sequence::prepend(vec![Value::Int(1), Value::Int(2)], None).unwrap();
    let full = pair();
    let weak = full.downgrade();
    let tail = full.tail().unwrap();
    assert!(weak.matches(&full.clone()));
    assert_eq!(full.cache_key().0, tail.cache_key().0);
    assert_ne!(full.cache_key(), tail.cache_key());
    assert!(!weak.matches(&tail));
    assert!(!weak.matches(&pair()));
    drop(full);
    assert!(weak.is_alive());
    drop(tail);
    assert!(!weak.is_alive());
    assert!(!weak.matches(&pair()));
}

#[test]
fn chunk_tails_share_storage_and_preserve_spliced_offsets() {
    let list = Value::sequence((1..=4).map(Value::Int).collect()).unwrap();
    let full = list.sequence_ref().unwrap();
    let tail = full.tail().unwrap();
    let mut cursor = full.iter();
    assert!(!cursor.shares_remaining(&tail.iter()));
    cursor.next();
    // shares_remaining compares the backing node pointer and absolute offset.
    assert!(cursor.shares_remaining(&tail.iter()));
    assert_eq!(tail.head().unwrap().int().unwrap(), 2);
    assert_eq!(tail.len(), 3);
    assert!(std::ptr::eq(tail.as_slice(), &full.as_slice()[1..]));

    let spliced = Sequence::prepend(vec![Value::Int(0), Value::Int(1)], Some(&tail)).unwrap();
    let suffix = spliced.tail().unwrap();
    let ints = |seq: &Sequence| seq.iter().map(|v| v.int().unwrap()).collect::<Vec<_>>();
    assert_eq!(ints(&suffix), [1, 2, 3, 4]);
    assert!(suffix.tail().unwrap().iter().shares_remaining(&tail.iter()));
    // Populate the flat cache through a suffix before reading the whole list.
    assert_eq!(suffix.as_slice().len(), 4);
    assert!(std::ptr::eq(suffix.as_slice(), &spliced.as_slice()[1..]));
    assert_eq!(spliced.as_slice()[0].int().unwrap(), 0);
    let mut vm = Vm::new(program(function(
        "init",
        0,
        1,
        vec![Op::Int(0, 0), Op::Return(0)],
    )))
    .unwrap();
    let suffix = Value::List(suffix);
    assert_eq!(vm.same_bounded(&list, &suffix, 1), None);
    assert_eq!(vm.same_bounded(&list, &suffix, 2), Some(true));
    let whole = Value::List(spliced);
    assert_eq!(
        Value::retained_bytes_many([&whole, &suffix], usize::MAX, 100),
        Some(bytes(&whole))
    );
}

fn bytes(value: &Value) -> usize {
    value.retained_bytes(usize::MAX, usize::MAX).unwrap()
}

#[test]
fn retained_budgets_include_fields_and_deduplicate_across_roots() {
    let text = Value::string("x".repeat(4096));
    let pair = Value::variant(0, vec![text.clone(), text.clone()]).unwrap();
    let size = bytes(&pair);
    assert!(size >= 4096 + 2 * size_of::<Value>() && size < 8192);
    assert_eq!(pair.retained_bytes(size - 1, 3), None);
    assert_eq!(pair.retained_bytes(size, 2), None);
    assert_eq!(pair.retained_bytes(size, 3), Some(size));
    assert_eq!(
        Value::retained_bytes_many([&text, &pair, &pair], size, 5),
        Some(size)
    );
    assert_eq!(Value::Int(0).retained_bytes(0, 0), None);
    assert_eq!(Value::Int(0).retained_bytes(0, 1), Some(0));
}

#[test]
fn slices_retain_the_entire_backing_allocation_once() {
    let bits = Value::bit_array(vec![0; 8192]);
    let slice = bits.bits().unwrap().slice(3, 1);
    assert!(slice.retained_bytes(8191, 100).is_none());
    assert!(Value::retained_bytes_many([&slice, &bits], 9000, 100).is_some());

    let list = Value::sequence(vec![
        Value::string("x".repeat(8192)),
        Value::Int(1),
        Value::Int(2),
    ])
    .unwrap();
    let suffix = Value::List(list.sequence_ref().unwrap().tail().unwrap());
    assert_eq!(suffix.list().unwrap().len(), 2);
    assert_eq!(bytes(&suffix), bytes(&list));
    assert!(bytes(&suffix) >= 8192);
    assert!(Value::retained_bytes_many([&list, &suffix], 9000, 8).is_some());
}

#[test]
fn deep_spines_and_flat_buffers_are_accounted_iteratively() {
    let mut tail = Sequence::prepend(vec![], None).unwrap();
    for i in 0..50_000 {
        tail = Sequence::prepend_one(Value::Int(i), Some(&tail)).unwrap();
    }
    let list = Value::List(tail);
    assert_eq!(list.retained_bytes(usize::MAX, 1000), None);
    let before = bytes(&list);
    let flat = list.list().unwrap();
    assert!(bytes(&list) >= before + size_of_val(flat));
    let mut nested = list;
    for _ in 1..crate::VALUE_DEPTH_LIMIT {
        nested = Value::variant(0, vec![nested]).unwrap();
    }
    assert!(bytes(&nested) > before);
}

#[test]
fn captures_and_dictionary_keys_and_values_share_a_budget() {
    let mut p = program(function("init", 0, 1, vec![Op::Int(0, 0), Op::Return(0)]));
    p.functions.extend([
        function(
            "closures",
            2,
            5,
            vec![
                Op::Closure(2, 1, vec![]),
                Op::Closure(3, 1, vec![0]),
                Op::Closure(4, 1, vec![0, 1]),
                Op::MakeVariant(0, 0, vec![2, 3, 4]),
                Op::Return(0),
            ],
        ),
        function(
            "dict",
            2,
            4,
            vec![
                Op::Native(2, Native::DictNew, vec![]),
                Op::Native(2, Native::DictInsert, vec![0, 1, 2]),
                Op::Int(3, 1),
                Op::Native(3, Native::DictInsert, vec![3, 3, 2]),
                Op::MakeVariant(0, 0, vec![2, 3]),
                Op::Return(0),
            ],
        ),
    ]);
    let mut vm = Vm::new(p).unwrap();
    let key = Value::string("k".repeat(4096));
    let value = Value::string("v".repeat(4096));
    let closures = vm.call(2, &[&key, &value]).unwrap();
    assert!(bytes(closures.field(0).unwrap()) < 4096);
    assert!(bytes(closures.field(1).unwrap()) >= 4096);
    assert!(bytes(closures.field(2).unwrap()) >= 8192);
    let dicts = vm.call(3, &[&key, &value]).unwrap();
    let large = dicts.field(1).unwrap();
    assert!(bytes(large) >= 8192);
    // The second trie shares the old leaf, so a second root only adds its Dict wrapper.
    let both = Value::retained_bytes_many([large, dicts.field(0).unwrap()], 9000, 10).unwrap();
    assert!(both > bytes(large));
    assert!(Value::retained_bytes_many([&closures, &dicts], 10_000, 100).is_some());
}
