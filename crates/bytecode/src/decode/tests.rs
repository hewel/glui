use super::*;
use crate::{
    BitKind, BitSegment, BitSize, BitSpec, Builtin, Content, Endian, Function, HEADER, Kind,
    Native, Op, Program, Site, Slot, Style, StyleRule, Symbols, Template, Window,
};

fn fixture() -> Package {
    let mut style = Style::default();
    style.token(StyleRule::default(), "ink", 0x121212).unwrap();
    Package {
        namespace: "examples.decoder".into(),
        permissions: vec!["network".into()],
        symbols: Symbols {
            model_fields: vec!["count".into()],
            messages: vec!["Increment".into()],
            effects: vec!["None".into()],
            view: "src/example.gleam:12".into(),
        },
        assets: [("img/icon.bin".into(), vec![0, 128, 255])].into(),
        window: Window {
            title: "日本語".into(),
            width: 480,
            height: 360,
        },
        template: Template {
            sites: vec![
                Site {
                    parent: None,
                    content: Content::Element {
                        kind: Kind::Text,
                        style: 0,
                        text: "Count".into(),
                        placeholder: String::new(),
                        binding: Some(0),
                        click: None,
                        input: None,
                    },
                },
                Site {
                    parent: Some(0),
                    content: Content::Fragment(0),
                },
            ],
            styles: vec![style],
        },
        program: Program {
            functions: vec![Function {
                name: "view".into(),
                arity: 1,
                registers: 2,
                code: vec![Op::Text(0, "Count".into()), Op::Return(0)],
                locations: vec![(0, "src/example.gleam:12".into())],
            }],
            init: 0,
            update: 0,
            slots: vec![Slot {
                function: 0,
                reads: Some(vec![0]),
            }],
            effects: true,
            subscriptions: Some(0),
            model_schema: "Int".into(),
        },
    }
}

#[test]
fn corners_and_independent_shadow_layers_survive_package_roundtrip() {
    use crate::Utility;
    let mut package = fixture();
    let style = &mut package.template.styles[0];
    let rule = StyleRule::default();
    style.property(rule, "corners", [0, 3, 7, 11]).unwrap();
    for (i, kind) in [Utility::Outset, Utility::Contact, Utility::InsetShadow]
        .into_iter()
        .enumerate()
    {
        style
            .shadow_layer(rule, kind, [-2, i as i64, 9, -3], 0xfedcba32)
            .unwrap();
    }
    let decoded = Package::decode(&package.encode().unwrap()).unwrap();
    assert_eq!(decoded.template.styles, package.template.styles);
    assert_eq!(decoded.template.styles[0].declarations.len(), 5);
}

fn payload(package: &Package) -> Vec<u8> {
    options().serialize(package).unwrap()
}

fn budget() -> Budget {
    Budget {
        storage: DECODED_BYTES_LIMIT,
        elements: COLLECTION_ELEMENTS_LIMIT,
        resources: RESOURCE_BYTES_LIMIT,
    }
}

fn failure(result: bincode::Result<Package>) -> String {
    result
        .err()
        .expect("decoder accepted an over-budget package")
        .to_string()
}

#[test]
fn representative_package_round_trips_with_strict_v4_framing() {
    let mut encoded = fixture().encode().unwrap();
    let start = HEADER.len() + 4;
    assert!(encoded.starts_with(b"GGUI\x04"));
    let decoded = Package::decode(&encoded).unwrap();
    assert_eq!(decoded.window.title, "日本語");
    assert_eq!(decoded.assets["img/icon.bin"], [0, 128, 255]);
    assert_eq!(decoded.symbols.messages, ["Increment"]);
    assert!(matches!(
        decoded.template.sites[1].content,
        Content::Fragment(0)
    ));
    assert_eq!(decoded.template.styles[0], fixture().template.styles[0]);
    assert!(
        matches!(decoded.program.functions[0].code[0], Op::Text(0, ref text) if text == "Count")
    );
    assert_eq!(decoded.program.slots[0].reads.as_deref(), Some(&[0][..]));

    encoded.push(0);
    assert!(
        Package::decode(&encoded)
            .err()
            .unwrap()
            .contains("checksum mismatch")
    );
    let checksum = crc32fast::hash(&encoded[start..]).to_le_bytes();
    encoded[HEADER.len()..start].copy_from_slice(&checksum);
    assert!(
        Package::decode(&encoded)
            .err()
            .unwrap()
            .contains("trailing GGUI package data")
    );
}

#[test]
fn storage_is_shared_by_template_text_program_literals_and_assets() {
    let mut package = fixture();
    let large = 4096;
    let Content::Element { text, .. } = &mut package.template.sites[0].content else {
        unreachable!()
    };
    *text = "t".repeat(large);
    package.program.functions[0].code[0] = Op::Text(0, "p".repeat(large));
    package
        .assets
        .get_mut("img/icon.bin")
        .unwrap()
        .resize(large, 7);
    let limits = Budget {
        storage: 3 * large - 1,
        ..budget()
    };
    assert!(failure(with_budget(&payload(&package), limits)).contains(STORAGE_ERROR));

    let mut without_template_text = package.clone();
    let Content::Element { text, .. } = &mut without_template_text.template.sites[0].content else {
        unreachable!()
    };
    text.clear();
    let mut without_program_text = package.clone();
    without_program_text.program.functions[0].code[0] = Op::Text(0, String::new());
    let mut without_asset_bytes = package;
    without_asset_bytes
        .assets
        .get_mut("img/icon.bin")
        .unwrap()
        .clear();
    for fits in [
        without_template_text,
        without_program_text,
        without_asset_bytes,
    ] {
        let decoded = with_budget(&payload(&fits), limits).unwrap();
        assert_eq!(decoded.window.title, fits.window.title);
    }
}

#[test]
fn nested_operand_collections_are_charged_before_decoding_their_contents() {
    let args = vec![0; 64];
    let bits = BitSegment {
        value: 0,
        spec: BitSpec {
            kind: BitKind::Int,
            size: BitSize::Default,
            endian: Endian::Big,
            signed: false,
        },
    };
    let cases = vec![(0, 0); args.len()];
    let segments = vec![bits; args.len()];
    let mut package = fixture();
    let limits = Budget {
        elements: 32,
        ..budget()
    };
    for op in [
        Op::List(0, args.clone(), None),
        Op::Closure(0, 0, args.clone()),
        Op::Apply(0, 0, args.clone()),
        Op::Builtin(0, Builtin::Length, args.clone()),
        Op::Native(0, Native::Identity, args.clone()),
        Op::TailCall(0, args.clone()),
        Op::TailApply(0, args.clone()),
        Op::BitArray(0, segments),
        Op::MakeVariant(0, 0, args.clone()),
        Op::SwitchTag(0, cases, None),
        Op::Call(0, 0, args),
    ] {
        package.program.functions[0].code[0] = op;
        assert!(failure(with_budget(&payload(&package), limits)).contains(ELEMENTS_ERROR));
    }
}

#[test]
fn nested_collections_share_the_element_budget_across_sections() {
    let mut package = fixture();
    let limits = Budget {
        elements: 38,
        ..budget()
    };
    for index in 0..10 {
        package.template.styles[0]
            .token(StyleRule::default(), &format!("ink{index}"), 1)
            .unwrap();
    }
    package.program.slots[0].reads = Some(vec![0; 10]);
    package.program.functions[0].code[0] = Op::List(0, vec![0; 10], None);
    assert!(failure(with_budget(&payload(&package), limits)).contains(ELEMENTS_ERROR));
    package.program.slots[0].reads = None;
    let decoded = with_budget(&payload(&package), limits).unwrap();
    assert_eq!(decoded.template.styles[0].declarations.len(), 11);
    assert!(
        matches!(decoded.program.functions[0].code[0], Op::List(0, ref args, None) if args.len() == 10)
    );
}

#[test]
fn declared_collection_size_is_checked_before_reading_any_elements() {
    // A complete namespace and list length, but no permission strings.
    let prefix = options().serialize(&("", 1000u64)).unwrap();
    let limits = Budget {
        storage: 128,
        ..budget()
    };
    assert!(failure(with_budget(&prefix, limits)).contains(STORAGE_ERROR));
}

#[test]
fn full_resource_allowance_is_aggregate_and_does_not_include_code() {
    let mut package = fixture();
    let length = RESOURCE_BYTES_LIMIT / 2;
    package.assets = [
        ("one".into(), vec![7; length]),
        ("two".into(), vec![8; length]),
    ]
    .into();
    {
        let decoded = Package::decode(&package.encode().unwrap()).unwrap();
        assert_eq!(decoded.assets["one"].last(), Some(&7));
        assert_eq!(decoded.assets["two"].last(), Some(&8));
        assert_eq!(
            decoded.assets.values().map(Vec::len).sum::<usize>(),
            RESOURCE_BYTES_LIMIT
        );
    }
    package.assets.get_mut("two").unwrap().push(9);
    assert!(
        Package::decode(&package.encode().unwrap())
            .err()
            .unwrap()
            .contains(RESOURCES_ERROR)
    );
}
