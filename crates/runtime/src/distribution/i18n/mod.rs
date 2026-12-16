mod codegen;
mod parser;
mod validate;

use std::{
    collections::BTreeMap,
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, anyhow, bail, ensure};

struct Catalog {
    path: PathBuf,
    tag: String,
    entries: BTreeMap<String, parser::Entry>,
}

pub(super) fn command(mut args: impl Iterator<Item = OsString>) -> Result<()> {
    let mut input = None;
    let mut output = None;
    let mut default = None;
    let mut check = false;
    while let Some(arg) = args.next() {
        let flag = arg.to_str().context("invalid i18n option")?;
        let slot = match flag {
            "--input" => &mut input,
            "--output" => &mut output,
            "--default" => &mut default,
            "--check" if !check => {
                check = true;
                continue;
            }
            _ => bail!("unknown or repeated i18n option `{flag}`"),
        };
        ensure!(slot.is_none(), "repeated i18n option `{flag}`");
        *slot = Some(
            args.next()
                .with_context(|| format!("expected value for {flag}"))?,
        );
    }
    let input = PathBuf::from(input.context("missing --input DIR")?);
    let output = PathBuf::from(output.context("missing --output FILE")?);
    let default = default.context("missing --default LOCALE")?;
    let default = default.to_str().context("invalid --default locale")?;
    let generated = codegen::generate(&load(&input, default)?)?;
    if check {
        let current = fs::read(&output).with_context(|| {
            format!(
                "cannot read {}; regenerate with glui i18n without --check",
                output.display()
            )
        })?;
        ensure!(
            current == generated.as_bytes(),
            "{} is out of date; regenerate with glui i18n without --check",
            output.display()
        );
    } else {
        if let Some(parent) = output.parent() {
            fs::create_dir_all(parent).with_context(|| format!("creating {}", parent.display()))?;
        }
        fs::write(&output, generated).with_context(|| format!("writing {}", output.display()))?;
    }
    Ok(())
}

fn load(input: &Path, default: &str) -> Result<Vec<Catalog>> {
    let (default, _) =
        validate::locale(default).ok_or_else(|| anyhow!("invalid --default locale `{default}`"))?;
    let mut files = vec![];
    for entry in fs::read_dir(input).with_context(|| format!("reading {}", input.display()))? {
        let path = entry?.path();
        if path
            .file_name()
            .is_some_and(|s| s.as_encoded_bytes().ends_with(b".ftl"))
            && path.is_file()
        {
            files.push(path);
        }
    }
    files.sort_unstable();
    let mut resources = BTreeMap::new();
    let mut catalogs = vec![];
    for path in &files {
        let (tag, end) = path
            .file_stem()
            .and_then(|s| s.to_str())
            .and_then(validate::locale)
            .ok_or_else(|| anyhow!("{}:1:1: invalid locale filename", path.display()))?;
        if let Some(previous) = resources.insert(tag[..end].to_owned(), path) {
            bail!(
                "{}:1:1: duplicate locale `{tag}` (same resource as {})",
                path.display(),
                previous.display()
            );
        }
        let source =
            fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        let entries = parser::parse(path, &source)?;
        catalogs.push(Catalog {
            path: path.clone(),
            tag,
            entries,
        });
    }
    let index = catalogs
        .iter()
        .position(|c| c.tag == default)
        .ok_or_else(|| {
            anyhow!(
                "{}:1:1: missing default locale `{default}`",
                input.join(format!("{default}.ftl")).display()
            )
        })?;
    catalogs[..=index].rotate_right(1);
    Ok(catalogs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct Fixture(PathBuf);

    impl Fixture {
        fn new(files: &[(&str, &str)]) -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let path = std::env::temp_dir().join(format!(
                "glui-i18n-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).unwrap();
            let fixture = Self(path);
            for (name, text) in files {
                fs::write(fixture.0.join(name), text).unwrap();
            }
            fixture
        }

        fn run(&self, check: bool) -> Result<()> {
            let mut args = vec![
                "--input".into(),
                self.0.clone().into_os_string(),
                "--default".into(),
                "EN".into(),
                "--output".into(),
                self.0.join("src/messages.gleam").into_os_string(),
            ];
            if check {
                args.push("--check".into());
            }
            command(args.into_iter())
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }

    fn generate(source: &str) -> Result<String> {
        let path = PathBuf::from("en.ftl");
        codegen::generate(&[Catalog {
            entries: parser::parse(&path, source)?,
            path,
            tag: "en".into(),
        }])
    }

    #[test]
    fn patterns_attributes_and_escaping() {
        let output = generate(
            r###"### Resource
## Group
# Message
invite =
    Hello { $first-name }!
      {"{"}quoted{"}"} {"\"\\\u0041\u000a\u000d\u0009"}

    End
    .heading = Title
button =
    .label = Press
"###,
        )
        .unwrap();
        assert!(
            output.contains(
                r#"i18n.Pattern("Hello {first-name}!\n  {{quoted}} \"\\A\n\r\t\n\nEnd")"#
            ),
            "{output}"
        );
        assert!(output.contains("pub fn invite_heading(t: i18n.Translator) -> String {\n  i18n.text(t, \"invite.heading\", [])\n}"));
        assert!(output.contains("first_name first_name: String"));
        assert!(output.contains(r#"#("first-name", i18n.Text(first_name))"#));
        assert!(output.contains("pub fn button_label("));
        assert!(!output.contains("pub fn button("));
    }

    #[test]
    fn nested_selects_with_surrounding_text() {
        let output = generate("rank = Hi { $kind ->\n  [guest] { ORDINAL($n) ->\n    [-1] None\n    [one] First\n   *[other] { $n }th\n  }\n *[member]\n    Friend\n}!\n").unwrap();
        for fragment in [
            "i18n.SelectMessage(\"kind\"",
            "i18n.Ordinal(\"n\"",
            "#(-1, i18n.Pattern(\"Hi None!\"))",
            "#(i18n.One, i18n.Pattern(\"Hi First!\"))",
            "i18n.Pattern(\"Hi {n}th!\")",
            "i18n.Pattern(\"Hi Friend!\")",
            "kind kind: String, n n: Int",
            "i18n.Select(kind)",
        ] {
            assert!(output.contains(fragment), "{output}");
        }
    }

    #[test]
    fn catalogs_and_check_mode() {
        let fixture = Fixture::new(&[
            ("zh-hANS.ftl", "count = { $count } 条\nglui-close = 关闭"),
            (
                "en.ftl",
                "count = { $count ->\n  [0] Empty\n  [one] One\n *[other] { $count } items\n}\nglui-close = Close { $title }",
            ),
            ("ar.ftl", ""),
            ("ignore.txt", "invalid"),
        ]);
        let file = fixture.0.join("src/messages.gleam");
        assert!(
            fixture
                .run(true)
                .unwrap_err()
                .to_string()
                .contains("regenerate")
        );
        assert!(!file.exists());
        fixture.run(false).unwrap();
        let out = fs::read_to_string(&file).unwrap();
        assert!(out.contains("i18n.parse(\"zh-Hans\")"));
        assert!(out.contains("i18n.Cardinal(\"count\""));
        assert!(out.contains("#(0, i18n.Pattern(\"Empty\"))"));
        assert!(out.contains("pub fn count(t: i18n.Translator, count count: Int)"));
        assert!(out.contains("i18n.Integer(count)"));
        assert!(out.contains("#(\"glui-close\", i18n.Pattern(\"关闭\"))"));
        assert!(out.contains("pub fn glui_close(t: i18n.Translator, title title: String) -> String"));
        fixture.run(true).unwrap();
        fs::write(&file, "drift").unwrap();
        assert!(
            fixture
                .run(true)
                .unwrap_err()
                .to_string()
                .contains("regenerate")
        );
        assert_eq!(fs::read_to_string(file).unwrap(), "drift");
    }

    #[test]
    fn source_diagnostics() {
        for (text, error) in [
            ("a = A\na = B", "2:1: duplicate message"),
            ("a =\n .b = B\n .b = C", "3:2: duplicate attribute"),
            (
                "a = { $v ->\n [one] x\n [one] y\n}",
                "3:2: duplicate variant",
            ),
            ("a = { $v ->\n [one] x\n}", "1:5: missing default"),
            ("a = { $v ->\n *[one] x\n}", "2:2: plural default"),
            ("a = { ORDINAL($v) ->\n *[few] x\n}", "2:2: plural default"),
            ("a = { ORDINAL($v) ->\n *[x] x\n}", "2:2: invalid ORDINAL"),
            ("a = { $v ->\n *[a] x\n *[b] y\n}", "3:2: multiple default"),
            ("-term = x", "1:1: Fluent terms"),
            ("a = { ref }", "1:7: unsupported"),
            ("a = { NUMBER($v) }", "1:7: unsupported"),
            ("a = {", "1:6: unsupported"),
            ("a = 字}", "1:6: stray"),
            ("a-b = A\na_b = B", "2:1: Gleam function collision"),
            ("a = { $x-y }{ $x_y }", "1:1: Gleam parameter collision"),
        ] {
            let msg = generate(text).unwrap_err().to_string();
            assert!(msg.starts_with(&format!("en.ftl:{error}")), "{msg}");
        }
        let output = generate("case = { $type }{ $t }").unwrap();
        assert!(
            output.contains("pub fn case_(t_: i18n.Translator, t t: String, type_ type_: String)")
        );
    }

    #[test]
    fn depth_limit() {
        let nested = |n| {
            format!(
                "a = {}x{}",
                "{ $v ->\n *[other] ".repeat(n),
                "\n }".repeat(n)
            )
        };
        assert!(
            generate(&nested(8))
                .unwrap()
                .contains("i18n.Pattern(\"x\")")
        );
        assert!(
            generate(&nested(9))
                .unwrap_err()
                .to_string()
                .contains("en.ftl:9:11: selector nesting")
        );
    }

    #[test]
    fn locale_structure() {
        for raw in [
            "",
            "a",
            "abcd",
            "en_US",
            "fr--FR",
            "en-abc",
            "en-1901-1901",
            "en-u",
            "en-x",
            "en-u-ca-U-nu",
            "en-abcdefghi",
        ] {
            assert!(validate::locale(raw).is_none(), "{raw}");
        }
        assert_eq!(
            validate::locale("SR-lATN-rs-1994-U-CA-GREGORY-X-A")
                .unwrap()
                .0,
            "sr-Latn-RS-1994-u-ca-gregory-x-a"
        );
        assert_eq!(validate::locale("ES-419").unwrap().0, "es-419");
    }

    #[test]
    fn catalog_diagnostics() {
        for (files, message) in [
            (vec![("bad_tag.ftl", "")], "bad_tag.ftl:1:1: invalid locale"),
            (vec![("fr.ftl", "")], "en.ftl:1:1: missing default"),
            (
                vec![("en.ftl", ""), ("en-x-app.ftl", "")],
                ":1:1: duplicate locale",
            ),
            (
                vec![("en.ftl", ""), ("fr.ftl", "wrong = oui")],
                "fr.ftl:1:1: unknown key",
            ),
            (
                vec![("en.ftl", ""), ("fr.ftl", "glui-close = Fermer")],
                "fr.ftl:1:1: unknown key `glui-close` in non-default locale",
            ),
            (
                vec![("en.ftl", "a = { $x }"), ("fr.ftl", "a = { $y }")],
                "fr.ftl:1:7: unknown variable",
            ),
            (
                vec![
                    ("en.ftl", "a = { $x ->\n *[other] X\n}"),
                    ("fr.ftl", "a = { $x ->\n *[a] X\n}"),
                ],
                "fr.ftl:1:7: conflicting Integer and Select",
            ),
        ] {
            let err = Fixture::new(&files).run(false).unwrap_err().to_string();
            assert!(err.contains(message), "{err}");
        }
        let fixture = Fixture::new(&[("en.ftl", ""), ("EN.ftl", "")]);
        if fs::read_dir(&fixture.0).unwrap().count() == 2 {
            assert!(
                fixture
                    .run(false)
                    .unwrap_err()
                    .to_string()
                    .contains("en.ftl:1:1: duplicate locale")
            );
        }
    }
}
