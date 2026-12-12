use ibex_compile::{CompileOptions, compile_source};
use ibex_vm::VmConfig;

use super::*;
use crate::protocol::{MAX_BATCH_STRING_BYTES, MAX_STRING_BYTES};

fn eval(vm: &mut Vm, body: &str) -> Value {
    let source = format!("globalThis.batch = (function () {{\n{body}\n}})();");
    let code = compile_source(&source, &CompileOptions::default()).unwrap();
    vm.set_fuel_budget(5_000_000);
    vm.run_module(code).unwrap();
    vm.get_global("batch")
}

fn reject(vm: &mut Vm, body: &str, reason: &str) {
    let value = eval(vm, body);
    let error = decode(vm, value).unwrap_err().to_string();
    assert!(error.contains(reason), "expected {reason:?}, got {error:?}");
    assert!(!error.contains("private-payload"));
}

#[test]
fn preserves_string_content_and_nullable_fields() {
    let mut vm = Vm::new(VmConfig::default()).unwrap();
    let value = eval(
        &mut vm,
        r#"
        return [
            ["el", 4294967295, "my-widget"],
            ["attr", 4294967295, "data-track", ""],
            ["attr", 4294967295, "aria-label", null],
            ["text", 2, "ASCII"],
            ["setText", 2, "café"],
            ["setText", 2, "漢字\uD83D\uDE80"],
            ["insert", 4294967295, 2, null],
            ["insert", 0, 4294967295, 3],
            ["prop", 4294967295, "value", "typed"],
            ["prop", 4294967295, "checked", null],
            ["scrollTo", 2, 4294967295, 0],
            ["focus", 2],
            ["scrollIntoView", 2],
            ["listen", 2, 4294967295],
            ["decide", 2, 0],
        ];
        "#,
    );
    let ops = decode(&vm, value).unwrap();
    assert!(matches!(ops[3], Op::Text(_, Cow::Borrowed("ASCII"))));
    let ops: Vec<_> = ops.into_iter().map(Op::into_owned).collect();
    drop(vm);
    assert_eq!(
        ops,
        [
            Op::Element(u32::MAX, "my-widget".into()),
            Op::Attr(u32::MAX, "data-track".into(), Some("".into())),
            Op::Attr(u32::MAX, "aria-label".into(), None),
            Op::Text(2, "ASCII".into()),
            Op::SetText(2, "café".into()),
            Op::SetText(2, "漢字🚀".into()),
            Op::Insert(u32::MAX, 2, None),
            Op::Insert(0, u32::MAX, Some(3)),
            Op::Prop(u32::MAX, "value".into(), Some("typed".into())),
            Op::Prop(u32::MAX, "checked".into(), None),
            Op::ScrollTo(2, u32::MAX, 0),
            Op::Focus(2),
            Op::ScrollIntoView(2),
            Op::Listen(2, u32::MAX),
            Op::Decide(2, 0),
        ]
    );
}

#[test]
fn rejects_malformed_and_sparse_tuples_with_operation_index() {
    let mut vm = Vm::new(VmConfig::default()).unwrap();
    reject(&mut vm, "return {length: 0};", "expected batch array");
    for bad in [
        "[]",
        "[false, 1]",
        "['private-payload', 1]",
        "['remove']",
        "['remove', 1, null]",
        "['remove', 1, null, null, null]",
        "['remove', '1']",
        "['remove', -1]",
        "['remove', 4294967296]",
        "['remove', 1.5]",
        "['remove', NaN]",
        "['remove', Infinity]",
        "['el', 1, '']",
        "['el', 1, 'private-payload>']",
        "['attr', 1, 'data x', 'value']",
        "['attr', 1, 'class', undefined]",
        "['prop', 1, 0, null]",
        "['prop', 1, 'data x', null]",
        "['prop', 1, 'checked', true]",
        "['prop', 1, 'checked', undefined]",
        "['scrollTo', 1, -1, 0]",
        "['scrollTo', 1, 0, 4294967296]",
        "['scrollTo', 1, 0, 1.5]",
        "['scrollTo', 1, NaN, Infinity]",
        "['scrollIntoView', 1, null]",
        "['listen', 1, '1']",
        "['decide', 1, null]",
        "['insert', 0, 1, undefined]",
        "['insert', 0, 1, ,]",
        "['text', 1, null]",
        "['text', 1, String.fromCharCode(0xd800)]",
        "null",
        "undefined",
    ] {
        reject(
            &mut vm,
            &format!("return [['remove', 1], {bad}];"),
            "operation 1:",
        );
    }
    reject(
        &mut vm,
        "return [['remove', 1], , ['remove', 2]];",
        "operation 1:",
    );
    reject(
        &mut vm,
        "const batch = [['remove', 1]]; batch.length = 3; return batch;",
        "operation 1:",
    );
}

#[cfg(feature = "gui-bench")]
#[test]
fn numeric_operations_keep_property_names_and_full_width_operands() {
    use crate::protocol::schema::*;

    let mut vm = Vm::new(VmConfig::default()).unwrap();
    let value = eval(
        &mut vm,
        &format!(
            "return [[{PROP}, 1, 'value', ''], [{PROP}, 1, 'checked', null],
                     [{SCROLL_TO}, 1, 4294967295, 0], [{FOCUS}, 1], [{SCROLL_INTO_VIEW}, 1],
                     [{LISTEN}, 1, 4294967295], [{DECIDE}, 1, 2147483648]];"
        ),
    );
    assert_eq!(
        decode_numeric(&vm, value).unwrap(),
        [
            Op::Prop(1, "value".into(), Some("".into())),
            Op::Prop(1, "checked".into(), None),
            Op::ScrollTo(1, u32::MAX, 0),
            Op::Focus(1),
            Op::ScrollIntoView(1),
            Op::Listen(1, u32::MAX),
            Op::Decide(1, 1 << 31),
        ]
    );

    for tuple in [
        format!("[{PROP}, 1, 0, null]"),
        format!("[{PROP}, 1, 'value', false]"),
        format!("[{SCROLL_TO}, 1, 1]"),
        format!("[{SCROLL_TO}, 1, 0, 4294967296]"),
        format!("[{LISTEN}, 1, -1]"),
        format!("[{DECIDE}, 1, 0.5]"),
    ] {
        let value = eval(&mut vm, &format!("return [[{REMOVE}, 1], {tuple}];"));
        let error = decode_numeric(&vm, value).unwrap_err().to_string();
        assert!(error.starts_with("operation 1:"), "{tuple}: {error}");
    }
}

#[test]
fn bounds_physical_and_declared_batch_length() {
    let mut vm = Vm::new(VmConfig::default()).unwrap();
    let value = eval(
        &mut vm,
        &format!(
            "const batch = []; const tuple = ['remove', 4294967295];
             for (let i = 0; i < {MAX_OPS}; i++) batch.push(tuple);
             return batch;"
        ),
    );
    {
        let ops = decode(&vm, value).unwrap();
        assert_eq!(ops.len(), MAX_OPS);
        assert!(ops.iter().all(|op| *op == Op::Remove(u32::MAX)));
    }
    reject(
        &mut vm,
        &format!("return new Array({});", MAX_OPS + 1),
        &format!("operation {MAX_OPS}: batch operation limit exceeded"),
    );
}

#[test]
fn bounds_utf8_bytes_per_string_and_across_repeated_strings() {
    let mut vm = Vm::new(VmConfig::default()).unwrap();
    // Two-byte UTF-8 for Latin-1, four bytes for a supplementary-plane scalar.
    for (scalar, width) in [("é", 2), ("🚀", 4)] {
        let count = MAX_STRING_BYTES / width;
        let value = eval(
            &mut vm,
            &format!("return [['text', 1, '{scalar}'.repeat({count})]];"),
        );
        assert!(
            matches!(&decode(&vm, value).unwrap()[..], [Op::Text(1, text)] if text.len() == MAX_STRING_BYTES)
        );
        reject(
            &mut vm,
            &format!("return [['text', 1, '{scalar}'.repeat({})]];", count + 1),
            "operation 0: field 2: string byte limit exceeded",
        );
    }
    let full_strings = MAX_BATCH_STRING_BYTES / MAX_STRING_BYTES - 1;
    let tail_bytes = MAX_BATCH_STRING_BYTES - full_strings * (MAX_STRING_BYTES + 4) - 4;
    let body = format!(
        "const tuple = ['text', 1, 'a'.repeat({MAX_STRING_BYTES})]; const batch = [];
         for (let i = 0; i < {full_strings}; i++) batch.push(tuple);
         batch.push(['text', 1, 'a'.repeat({tail_bytes})]);"
    );
    let value = eval(&mut vm, &format!("{body} return batch;"));
    assert!(
        matches!(decode(&vm, value).unwrap().last(), Some(Op::Text(1, text)) if text.len() == tail_bytes)
    );
    reject(
        &mut vm,
        &format!("{body} batch[{full_strings}][2] += 'a'; return batch;"),
        &format!("operation {full_strings}: field 2: string byte limit exceeded"),
    );
}
