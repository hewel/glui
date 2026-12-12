use super::*;
use crate::protocol::MAX_STRING_BYTES;

#[test]
fn decodes_json_escapes_without_losing_empty_or_null_fields() {
    let ops = decode_json(
        r#" [["text",4294967295,"\u00e9\uD83D\uDE80\n\"[]"],
              ["attr",4294967295,"title", ""],
              ["attr",4294967295,"title",null],
              ["insert",0,4294967295,null],
              ["prop",1,"value",""],
              ["prop",1,"value",null],
              ["scrollTo",1,0,4294967295],
              ["focus",1],
              ["scrollIntoView",1],
              ["listen",1,4294967295],
              ["decide",1,0]] "#,
    )
    .unwrap();
    assert_eq!(
        ops,
        [
            Op::Text(u32::MAX, "é🚀\n\"[]".into()),
            Op::Attr(u32::MAX, "title".into(), Some("".into())),
            Op::Attr(u32::MAX, "title".into(), None),
            Op::Insert(0, u32::MAX, None),
            Op::Prop(1, "value".into(), Some("".into())),
            Op::Prop(1, "value".into(), None),
            Op::ScrollTo(1, 0, u32::MAX),
            Op::Focus(1),
            Op::ScrollIntoView(1),
            Op::Listen(1, u32::MAX),
            Op::Decide(1, 0),
        ]
    );
}

#[test]
fn indexes_invalid_operations_without_echoing_payload() {
    for tuple in [
        r#"["private-payload",1]"#,
        r#"["remove",1,0]"#,
        r#"["remove",-1]"#,
        r#"["remove",4294967296]"#,
        r#"["remove",1.000000000000000001]"#,
        r#"["remove","1"]"#,
        r#"["el",1,"private-payload>"]"#,
        r#"["attr",1,"title",{}]"#,
        r#"["attr",1,"title",false]"#,
        r#"["prop",1,"value",false]"#,
        r#"["scrollTo",1,1.000000000000000001,0]"#,
        r#"["scrollTo",1,0,4294967296]"#,
        r#"["listen",1,-1]"#,
        r#"["decide",1,0.5]"#,
        r#"["text",1,null]"#,
        r#"{"private-payload":null}"#,
    ] {
        let error = decode_json(&format!(r#"[["remove",7],{tuple}]"#))
            .unwrap_err()
            .to_string();
        assert!(error.starts_with("operation 1:"), "{error:?}");
        assert!(!error.contains("private-payload"));
    }
    for invalid in [
        "[] []",
        r#"[["text",1,"\ud800"]]"#,
        r#"[["insert",0,1,undefined]]"#,
        r#"[["insert",0,1,]]"#,
        "[,]",
        "[[\"remove\",1],]",
        "[[\"remove\",1][\"remove\",2]]",
    ] {
        assert!(decode_json(invalid).is_err(), "{invalid:?}");
    }
}

#[test]
fn bounds_operation_count() {
    let prefix = r#"["remove",4294967295],"#.repeat(MAX_OPS - 1);
    let full = format!(r#"[{prefix}["remove",4294967295]]"#);
    let ops = decode_json(&full).unwrap();
    assert_eq!(ops.len(), MAX_OPS);
    assert!(ops.iter().all(|op| *op == Op::Remove(u32::MAX)));
    let extra = format!(r#"[{prefix}["remove",4294967295],["remove",1]]"#);
    assert_eq!(
        decode_json(&extra).unwrap_err().to_string(),
        format!("operation {MAX_OPS}: batch operation limit exceeded")
    );
}

#[test]
fn applies_string_limits_to_decoded_bytes_not_wire_bytes() {
    let at_limit = r"\u0000".repeat(MAX_STRING_BYTES);
    let full = format!(r#"[["text",1,"{at_limit}"]]"#);
    assert!(
        matches!(&decode_json(&full).unwrap()[..], [Op::Text(1, text)] if text.len() == MAX_STRING_BYTES)
    );
    let over_limit = format!(r#"[["text",1,"{at_limit}a"]]"#);
    assert_eq!(
        decode_json(&over_limit).unwrap_err().to_string(),
        "operation 0: field 2: string byte limit exceeded"
    );
}
