use super::*;
use crate::{
    AttrSource, BitKind, BitSegment, BitSize, BitSpec, Builtin, Content, Endian, FragmentShape,
    Function, HEADER, HandlerSource, Kind, Modifier, Native, Op, Program, Site, Slot, SlotInput,
    SlotKind, Style, StyleRule, StyleSource, SubTemplate, Symbols, Template, Window,
};

#[test]
fn motion_cascade_round_trips_per_property() {
    use crate::{BezierSpec, EasingSpec, MotionProperty::*, StyleValue::*, TimingSpec::*};
    let curve = BezierSpec::new(0.25, 0.1, 0.25, 1.0).unwrap();
    assert_eq!(curve.sample(-0.1), 0.0);
    assert_eq!(curve.sample(1.1), 1.0);
    assert!((curve.sample(0.5) - 0.80240338758).abs() < 1e-10);
    assert_eq!(
        BezierSpec::new(-0., -0., 1., -0.),
        BezierSpec::new(0., 0., 1., 0.)
    );
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -0.1, 1.1] {
        assert!(BezierSpec::new(bad, 0., 1., 1.).is_err());
        assert!(BezierSpec::new(0., 0., bad, 1.).is_err());
    }
    assert!(BezierSpec::new(0., f64::NAN, 1., 1.).is_err());
    assert!(BezierSpec::new(0., 0., 1., f64::INFINITY).is_err());
    let mut style = Style::default();
    let rule = StyleRule::default();
    let timing = Tween(140, EasingSpec::CubicBezier(curve));
    for property in [Opacity, Scale] {
        style.push(rule, Transition(property, timing));
        style.push(rule, TransitionDelay(property, 20));
    }
    style.push(rule, Transition(Scale, Spring(80)));
    style.push(rule, TransitionDelay(Scale, 0));
    style.property(rule, "scale", [0; 4]).unwrap();
    let mut package = fixture();
    package.template.styles[0] = style;
    let decoded = Package::decode(&package.encode().unwrap()).unwrap();
    let values: Vec<_> = decoded.template.styles[0]
        .declarations
        .iter()
        .map(|d| &d.value)
        .collect();
    assert_eq!(
        values,
        [
            &Number(crate::StyleField::Scale, [0; 4]),
            &Transition(Opacity, timing),
            &Transition(Scale, Spring(80)),
            &TransitionDelay(Opacity, 20),
            &TransitionDelay(Scale, 0),
        ]
    );
}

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
            keyframes: vec![],
            subs: vec![SubTemplate {
                params: 0,
                sites: vec![
                    Site {
                        parent: None,
                        content: Content::Element {
                            kind: Kind::Text,
                            style: 0,
                            text: "Count".into(),
                            placeholder: String::new(),
                            binding: None,
                            click: None,
                            input: None,
                        },
                        modifiers: vec![],
                    },
                    Site {
                        parent: Some(0),
                        modifiers: vec![],
                        content: Content::Fragment {
                            slot: 0,
                            shape: FragmentShape::Node,
                        },
                    },
                ],
            }],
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
                owner: 0,
                inputs: vec![],
                kind: SlotKind::Binding,
            }],
            effects: true,
            subscriptions: Some(0),
            model_schema: "Int".into(),
        },
    }
}

#[test]
fn corner_shape_roundtrips_independently_of_radius() {
    use crate::{StyleField, StyleValue};

    let mut package = fixture();
    let mut style = Style::default();
    let base = StyleRule::default();
    style.property(base, "radius", [24, 0, 0, 0]).unwrap();
    for mode in [0, 1] {
        style
            .property(base, "corner_shape", [mode, 0, 0, 0])
            .unwrap();
        assert_eq!(
            style.declarations[1].value,
            StyleValue::Number(StyleField::CornerShape, [mode as i32, 0, 0, 0])
        );
    }
    for mode in [-1, 2] {
        assert!(
            style
                .property(base, "corner_shape", [mode, 0, 0, 0])
                .is_err()
        );
    }
    style.property(base, "corners", [4, 8, 12, 16]).unwrap();
    assert_eq!(style.declarations.len(), 2);
    assert_eq!(
        style.declarations[0].value,
        StyleValue::Corners([4, 8, 12, 16])
    );
    assert_eq!(
        style.declarations[1].value.field(),
        Some(StyleField::CornerShape)
    );
    package.template.styles[0] = style;
    let decoded = Package::decode(&package.encode().unwrap()).unwrap();
    assert_eq!(decoded.template.styles, package.template.styles);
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
fn representative_package_round_trips_with_strict_v8_framing() {
    let mut encoded = fixture().encode().unwrap();
    let start = HEADER.len() + 4;
    assert!(encoded.starts_with(b"GLUI\x08"));
    assert_eq!(
        Package::decode(b"GLUI\x07").err().unwrap(),
        "expected GLUI v8; rebuild the application"
    );
    let decoded = Package::decode(&encoded).unwrap();
    assert_eq!(decoded.window.title, "日本語");
    assert_eq!(decoded.assets["img/icon.bin"], [0, 128, 255]);
    assert_eq!(decoded.symbols.messages, ["Increment"]);
    assert!(matches!(
        decoded.template.subs[0].sites[1].content,
        Content::Fragment {
            slot: 0,
            shape: FragmentShape::Node
        }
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
            .contains("trailing GLUI package data")
    );
}

#[test]
fn oversized_subscription_index_cannot_wrap_to_function_zero() {
    let package = fixture();
    let mut encoded = package.encode().unwrap();
    let start = HEADER.len() + 4;
    assert_eq!(
        Package::decode(&encoded[..start - 1]).err().unwrap(),
        "truncated GLUI package"
    );

    // Replace the final two Program fields, keeping the schema and CRC valid
    // so the decoder must reject the index itself, not a damaged envelope.
    let schema = &package.program.model_schema;
    let suffix = options().serialize(&(Some(0u16), schema)).unwrap();
    assert!(encoded.ends_with(&suffix));
    encoded.truncate(encoded.len() - suffix.len());
    let index = u64::from(u32::MAX) + 1;
    options()
        .serialize_into(&mut encoded, &(Some(index), schema))
        .unwrap();
    let checksum = crc32fast::hash(&encoded[start..]).to_le_bytes();
    encoded[HEADER.len()..start].copy_from_slice(&checksum);
    let error = Package::decode(&encoded).err().unwrap();
    assert!(error.contains(&index.to_string()), "{error}");
}

#[test]
fn frozen_v8_slot_and_template_layout() {
    let mut package = fixture();
    package.program.slots[0].kind = SlotKind::Derived;
    package.program.slots.push(Slot {
        function: 2,
        kind: SlotKind::Binding,
        reads: Some(vec![3]),
        owner: 4,
        inputs: vec![
            SlotInput::Derived(0),
            SlotInput::Param { owner: 5, index: 6 },
        ],
    });
    let element = Site {
        parent: Some(3),
        content: Content::Element {
            kind: Kind::Row,
            style: 4,
            text: "e".into(),
            placeholder: "f".into(),
            binding: Some(1),
            click: Some(2),
            input: Some(3),
        },
        modifiers: vec![
            Modifier::Attr(AttrSource::Static {
                key: "a".into(),
                value: "b".into(),
            }),
            Modifier::Attr(AttrSource::Fixed {
                key: "c".into(),
                value: 1,
            }),
            Modifier::Attr(AttrSource::Dynamic(2)),
            Modifier::Handler(HandlerSource::Fixed {
                name: "d".into(),
                capture: true,
                callback: 3,
            }),
            Modifier::Handler(HandlerSource::Dynamic(4)),
            Modifier::Style(StyleSource::Static(0)),
            Modifier::Style(StyleSource::Dynamic(5)),
            Modifier::Lifecycle(6),
        ],
    };
    package.template = Template {
        keyframes: vec![],
        styles: vec![],
        subs: vec![SubTemplate {
            params: 2,
            sites: vec![
                element,
                Site {
                    parent: None,
                    content: Content::Fragment {
                        slot: 6,
                        shape: FragmentShape::Children,
                    },
                    modifiers: vec![],
                },
                Site {
                    parent: None,
                    content: Content::Branch {
                        selector: 7,
                        shape: FragmentShape::Node,
                        arms: vec![9, 8],
                    },
                    modifiers: vec![],
                },
                Site {
                    parent: Some(1),
                    content: Content::Keyed { list: 10, row: 11 },
                    modifiers: vec![],
                },
            ],
        }],
    };
    let wire = options()
        .serialize(&(&package.program.slots, &package.template))
        .unwrap();
    assert_eq!(
        wire,
        [
            2, 0, 0, 1, 1, 0, 0, 0, // slots, derived
            2, 1, 1, 1, 3, 4, 2, 0, 0, 1, 5, 6, // binding with derived and parameter inputs
            0, 1, 2, 4, // styles, subs, params, sites
            1, 3, 0, 1, 4, 1, b'e', 1, b'f', 1, 1, 1, 2, 1, 3, 8, 0, 0, 1, b'a', 1, b'b', 0, 1, 1,
            b'c', 1, 0, 2, 2, // attributes
            1, 0, 1, b'd', 1, 3, 1, 1, 4, // handlers
            2, 0, 0, 2, 1, 5, // styles
            3, 6, // lifecycle
            0, 1, 6, 1, 0, // fragment
            0, 2, 7, 0, 2, 9, 8, 0, // branch
            1, 1, 3, 10, 11, 0, // keyed
            0, // keyframes
        ]
    );
    let decoded = Package::decode(&package.encode().unwrap()).unwrap();
    assert_eq!(decoded.program.slots, package.program.slots);
    for (actual, expected) in decoded.template.subs[0]
        .sites
        .iter()
        .zip(&package.template.subs[0].sites)
    {
        assert_eq!(actual.content, expected.content);
        assert_eq!(actual.modifiers, expected.modifiers);
    }
}

#[test]
fn scoped_collections_charge_declared_lengths_before_reading_elements() {
    // Empty namespace, permissions, symbols, assets, window and styles.
    let prefix = [0u8; 11];
    for (path, charged) in [
        (&[][..], 0),                                   // subs
        (&[1, 0][..], 1),                               // sites
        (&[1, 0, 1, 0, 1, 0, 0][..], 2),                // fragment modifiers
        (&[1, 0, 1, 0, 2, 0, 0][..], 2),                // branch arms
        (&[0][..], 0),                                  // keyframes
        (&[0, 1][..], 1),                               // initial values
        (&[0, 1, 0][..], 1),                            // steps
        (&[0, 1, 0, 1, 1, 0][..], 2),                   // step values
        (&[1, 0, 0, 0, 0, 0, 0, 1, 0, 1, 0, 0][..], 2), // slot inputs
    ] {
        let bytes = [&prefix[..], path, &[100]].concat();
        let limits = Budget {
            elements: charged + 99,
            ..budget()
        };
        assert!(
            failure(with_budget(&bytes, limits)).contains(ELEMENTS_ERROR),
            "{path:?}"
        );
        let limits = Budget {
            storage: 512,
            ..budget()
        };
        assert!(
            failure(with_budget(&bytes, limits)).contains(STORAGE_ERROR),
            "{path:?}"
        );
    }
}

#[test]
fn slot_inputs_and_modifiers_share_collection_and_string_budgets() {
    let mut package = fixture();
    let limits = Budget {
        elements: 32,
        ..budget()
    };
    with_budget(&payload(&package), limits).unwrap();
    package.program.slots[0].inputs = vec![SlotInput::Param { owner: 0, index: 1 }; 64];
    assert!(failure(with_budget(&payload(&package), limits)).contains(ELEMENTS_ERROR));
    package.program.slots[0].inputs.clear();
    package.template.subs[0].sites[0].modifiers = vec![Modifier::Style(StyleSource::Static(0)); 64];
    assert!(failure(with_budget(&payload(&package), limits)).contains(ELEMENTS_ERROR));
    for modifier in [
        Modifier::Attr(AttrSource::Static {
            key: "id".into(),
            value: "x".repeat(4096),
        }),
        Modifier::Attr(AttrSource::Fixed {
            key: "y".repeat(4096),
            value: 0,
        }),
        Modifier::Handler(HandlerSource::Fixed {
            name: "z".repeat(4096),
            capture: false,
            callback: 0,
        }),
    ] {
        package.template.subs[0].sites[0].modifiers = vec![modifier];
        let limits = Budget {
            storage: 4096,
            ..budget()
        };
        assert!(failure(with_budget(&payload(&package), limits)).contains(STORAGE_ERROR));
    }
}

#[test]
fn storage_is_shared_by_template_text_program_literals_and_assets() {
    let mut package = fixture();
    let large = 4096;
    let Content::Element { text, .. } = &mut package.template.subs[0].sites[0].content else {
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
    let Content::Element { text, .. } =
        &mut without_template_text.template.subs[0].sites[0].content
    else {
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
