use gleam_ui_bytecode::{Function, Op, Package, Program, Template, Window};
use gleam_ui_vm::Vm;

fn fixture() -> Package {
    Package {
        namespace: "examples.mutation".into(),
        window: Window {
            title: "稽核".into(),
            width: 400,
            height: 200,
        },
        template: Template::default(),
        assets: [("image.png".into(), (0..=255).collect())].into(),
        permissions: vec!["network".into()],
        symbols: Default::default(),
        program: Program {
            init: 0,
            update: 1,
            effects: false,
            subscriptions: None,
            slots: vec![],
            model_schema: "Int".into(),
            functions: vec![
                Function {
                    name: "init".into(),
                    arity: 0,
                    registers: 2,
                    locations: vec![],
                    code: vec![
                        Op::Int(0, 123),
                        Op::Int(1, 456),
                        Op::Add(0, 0, 1),
                        Op::Return(0),
                    ],
                },
                Function {
                    name: "update".into(),
                    arity: 2,
                    registers: 2,
                    locations: vec![],
                    code: vec![Op::Return(0)],
                },
            ],
        },
    }
}

#[test]
fn native_snapshot_matches_pixel_geometry_after_resize() {
    use gleam_ui_bytecode::{Content, Kind, Site, Style, StyleRule};
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let mut package = fixture();
    for (parent, declarations) in [
        (
            None,
            &[("background", 0x102030), ("start", 0), ("cross", 1)][..],
        ),
        (
            Some(0),
            &[("width", 24), ("height", 16), ("background", 0x80c0ff)][..],
        ),
    ] {
        let mut style = Style::default();
        for &(name, value) in declarations {
            style
                .property(StyleRule::default(), name, [value, 0, 0, 0])
                .unwrap();
        }
        package.template.sites.push(Site {
            parent,
            content: Content::Element {
                kind: Kind::Column,
                style: package.template.styles.len(),
                text: String::new(),
                placeholder: String::new(),
                binding: None,
                click: None,
                input: None,
            },
        });
        package.template.styles.push(style);
    }
    std::fs::write(root.join("geometry.gui"), package.encode().unwrap()).unwrap();
    std::fs::write(
        root.join("geometry.smoke"),
        "frame 64x32\nsnapshot actual.png\nmatches expected.png\n",
    )
    .unwrap();
    let expected = image::RgbaImage::from_fn(64, 32, |x, y| {
        if x < 24 && y < 16 {
            image::Rgba([128, 192, 255, 255])
        } else {
            image::Rgba([16, 32, 48, 255])
        }
    });
    expected.save(root.join("expected.png")).unwrap();
    let result = std::process::Command::new(env!("CARGO_BIN_EXE_gleam-ui"))
        .current_dir(root)
        .args(["geometry.gui", "--smoke", "geometry.smoke"])
        .output()
        .unwrap();
    let actual = image::open(root.join("actual.png")).unwrap().into_rgba8();
    let first = actual
        .enumerate_pixels()
        .find(|(x, y, c)| expected.get_pixel(*x, *y) != *c);
    assert!(
        result.status.success(),
        "first difference: {first:?}; {}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(actual, expected);
}

#[test]
fn rejects_truncations_and_bit_flips_in_code_metadata_and_resources() {
    let mut data = fixture().encode().unwrap();
    let decoded = Package::decode(&data).unwrap();
    assert_eq!(decoded.assets["image.png"][254], 254);
    for i in 0..data.len() {
        assert!(Package::decode(&data[..i]).is_err(), "accepted prefix {i}");
        for bit in 0..8 {
            data[i] ^= 1 << bit;
            assert!(
                Package::decode(&data).is_err(),
                "accepted damaged byte {i}, bit {bit}"
            );
            data[i] ^= 1 << bit;
        }
    }
}

#[test]
fn fuzz_decoded_register_operands_against_integer_semantics() {
    // Send well-formed, checksummed programs through the real decoder and
    // verifier; compare accepted arithmetic to a separate two-register oracle.
    let mut package = fixture();
    let mut state = 0x38d5_1131u32;
    let mut register = || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        if state & 7 == 7 {
            (state >> 16) as u16
        } else {
            (state & 1) as u16
        }
    };
    for _ in 0..1000 {
        let (dst, a, b, out) = (register(), register(), register(), register());
        let code = &mut package.program.functions[0].code;
        code[2] = Op::Add(dst, a, b);
        code[3] = Op::Return(out);
        let program = Package::decode(&package.encode().unwrap()).unwrap().program;
        let verified = Vm::new(program);
        if [dst, a, b, out].iter().any(|&r| r > 1) {
            assert!(verified.is_err());
        } else {
            let mut expected = [123_i64, 456];
            expected[dst as usize] = expected[a as usize] + expected[b as usize];
            let value = verified.unwrap().call(0, &[]).unwrap();
            assert_eq!(value.int().unwrap(), expected[out as usize]);
        }
    }
}
