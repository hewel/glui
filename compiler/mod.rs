use crate::{
    Error,
    ast::TypedConstant as Constant,
    build::Module,
    diagnostic::{Diagnostic, Label, Level, Location},
    io::FileSystemWriter,
    strings::convert_string_escape_chars,
};
use camino::Utf8Path;
use glui_bytecode::{Package, Window};
use num_traits::ToPrimitive;
use src_span::SrcSpan;
use std::collections::BTreeMap;

pub(crate) mod bundle;
mod dev;
pub(super) use dev::compile;
mod lower;
mod report;
pub mod session;
mod view;

type Result<T, E = (SrcSpan, &'static str)> = std::result::Result<T, E>;

#[derive(Debug, Clone, Copy, Default)]
pub struct LowerOptions {
    pub force_fragment: bool,
    pub reactivity_report: bool,
}

#[derive(Debug)]
pub struct LowerOutput {
    pub bytes: Vec<u8>,
    pub report: Option<String>,
}

fn emit_diagnostic(error: &Error, roots: &[Module], dependencies: &[Module]) {
    if let Error::NativeView(diagnostic) = error
        && std::env::var_os("GLUI_DIAGNOSTICS").is_some()
        && let Some(location) = &diagnostic.location
        && let Some(module) = roots
            .iter()
            .chain(dependencies)
            .find(|m| m.input_path == location.path)
    {
        let span = location.label.span;
        let prefix = module.code.get(..span.start as usize).unwrap_or("");
        let line = prefix.bytes().filter(|&b| b == b'\n').count();
        let column = prefix
            .rsplit('\n')
            .next()
            .unwrap_or("")
            .encode_utf16()
            .count();
        eprintln!(
            "{}",
            serde_json::json!({
                "source": "glui", "severity": 1, "file": format!("src/{}.gleam", module.name),
                "line": line, "character": column, "message": diagnostic.text
            })
        );
    }
}

fn diagnostic(module: &Module, (span, reason): (SrcSpan, impl Into<String>)) -> Error {
    Error::NativeView(Box::new(Diagnostic {
        title: "Cannot compile native application".into(),
        text: reason.into(),
        level: Level::Error,
        location: Some(Location {
            src: module.code.clone(),
            path: module.input_path.clone(),
            label: Label { text: None, span },
            extra_labels: vec![],
        }),
        hint: None,
    }))
}

fn lower(
    name: &str,
    roots: &[Module],
    dependencies: &[Module],
    out: &Utf8Path,
    io: &impl FileSystemWriter,
) -> crate::Result<()> {
    let destination = std::env::var("GLUI_REACTIVITY_REPORT").ok();
    let options = LowerOptions {
        force_fragment: std::env::var_os("GLUI_FORCE_FRAGMENT").is_some_and(|v| v == "1"),
        reactivity_report: destination.is_some(),
    };
    let compile = || {
        let mut assets = match bundle::assets(out) {
            Ok(assets) => assets,
            Err(reason) => {
                // Source errors take precedence over priv/ errors.
                let (entry, ..) = lower_package(name, roots, dependencies, &options)?;
                return Err(diagnostic(entry, (SrcSpan::new(0, 0), reason)));
            }
        };
        let output = lower_bytes(name, roots, dependencies, &mut assets, &options)?;
        if let (Some(destination), Some(json)) = (destination, output.report) {
            let path = Utf8Path::new(&destination);
            if destination == "-" || destination == "1" {
                eprintln!("{json}");
            } else if path.is_absolute() {
                io.write(path, &json)?;
            } else {
                let entry = roots
                    .iter()
                    .find(|m| m.name == name)
                    .expect("lowered entry");
                return Err(diagnostic(
                    entry,
                    (
                        SrcSpan::new(0, 0),
                        "GLUI_REACTIVITY_REPORT requires an absolute file path or - for stderr.",
                    ),
                ));
            }
        }
        io.write_bytes(&out.join("application.glui"), &output.bytes)
    };
    compile().inspect_err(|error| emit_diagnostic(error, roots, dependencies))
}

const ENCODE_ERROR: &str = "Cannot encode native package.";

pub(crate) fn lower_bytes(
    name: &str,
    roots: &[Module],
    dependencies: &[Module],
    assets: &mut BTreeMap<String, Vec<u8>>,
    options: &LowerOptions,
) -> crate::Result<LowerOutput> {
    let (entry, location, mut package, report) = lower_package(name, roots, dependencies, options)?;
    bundle::validate_assets(assets)
        .map_err(|reason| diagnostic(entry, (SrcSpan::new(0, 0), reason)))?;
    package.assets = std::mem::take(assets);
    let encoded = package.encode();
    *assets = package.assets;
    let bytes = encoded.map_err(|_| diagnostic(entry, (location, ENCODE_ERROR)))?;
    let report = report.map(|report| {
        report
            .json(entry, &package.template, &package.program.slots)
            .to_string()
    });
    Ok(LowerOutput { bytes, report })
}

fn lower_package<'a>(
    name: &str,
    roots: &'a [Module],
    dependencies: &'a [Module],
    options: &LowerOptions,
) -> crate::Result<(&'a Module, SrcSpan, Package, Option<report::Report<'a>>)> {
    let entry = roots
        .iter()
        .find(|m| m.name == name)
        .ok_or_else(|| Error::ModuleDoesNotExist {
            module: name.into(),
            suggestion: None,
        })?;
    let modules: Vec<_> = roots.iter().chain(dependencies).collect();
    let start = SrcSpan::new(0, 0);
    let view = entry
        .ast
        .definitions
        .functions
        .iter()
        .find(|f| {
            f.name.as_ref().is_some_and(|(_, name)| name == "view") && f.publicity.is_public()
        })
        .ok_or_else(|| diagnostic(entry, (start, "Export a view(model) function.")))?;
    let ir = view::View::analyze(entry, view, options.force_fragment, &modules)
        .map_err(|e| diagnostic(entry, e))?;
    let mut report = options.reactivity_report.then(report::Report::default);
    let (template, tasks) = ir.emit(report.as_mut());
    let mut source = entry;
    let program = lower::program(&modules, entry, view, &tasks, &mut source, report.as_mut())
        .map_err(|e| diagnostic(source, e))?;
    let window = window(entry).map_err(|e| diagnostic(entry, e))?;
    let package = Package {
        namespace: format!("{}.{}", entry.ast.type_info.package, name.replace('/', ".")),
        permissions: bundle::permissions(entry).map_err(|e| diagnostic(entry, e))?,
        symbols: bundle::symbols(entry, &modules, view),
        assets: BTreeMap::new(),
        window,
        template,
        program,
    };
    Ok((entry, view.location, package, report))
}

fn window(entry: &Module) -> Result<Window> {
    let Some(value) = entry
        .ast
        .definitions
        .constants
        .iter()
        .find(|c| c.publicity.is_public() && c.name == "window")
    else {
        return Ok(Window {
            title: entry.name.to_string(),
            width: 420,
            height: 300,
        });
    };
    if let Constant::Tuple { elements, .. } = value.value.as_ref()
        && let [
            Constant::String { value: title, .. },
            Constant::Int { int_value: w, .. },
            Constant::Int { int_value: h, .. },
        ] = elements.as_slice()
        && let Some(width) = w.to_u16().filter(|v| (1..=8192).contains(v))
        && let Some(height) = h.to_u16().filter(|v| (1..=8192).contains(v))
        && u32::from(width) * u32::from(height) <= 16_777_216
    {
        return Ok(Window {
            title: convert_string_escape_chars(title).to_string(),
            width,
            height,
        });
    }
    Err((
        value.location,
        "Expected pub const window = #(\"Title\", width, height) with dimensions from 1 to 8192 and at most 16,777,216 pixels.",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{build::Origin, type_::tests::compile_module};

    fn module(name: &str, source: &str, deps: Vec<(&str, &str, &str)>) -> Module {
        let ast = compile_module(name, source, None, deps).expect("valid test module");
        Module {
            name: ast.name.clone(),
            code: source.into(),
            mtime: std::time::SystemTime::UNIX_EPOCH,
            input_path: format!("src/{name}.gleam").into(),
            origin: Origin::Src,
            ast,
            extra: Default::default(),
            dependencies: Vec::new(),
        }
    }

    #[test]
    fn lowering_preserves_assets_through_encoding_and_errors() {
        let style = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../packages/glui/src/glui/style.gleam"
        ));
        let ui = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../packages/glui/src/glui.gleam"
        ));
        // Compile the SDK declarations without the helpers that import the standard library.
        let style = style.split_once("fn ").unwrap().0;
        let ui = &ui[ui.find("import glui/style").unwrap()..ui.find("pub fn ").unwrap()];
        let style_dep = ("glui", "glui/style", style);
        let dependencies = [
            module("glui/style", style, vec![]),
            module("glui", ui, vec![style_dep]),
        ];
        let roots = [module(
            "example",
            r#"import glui
pub fn init() { 0 }
pub fn update(model: Int, _message: Int) { model }
pub fn view(_model: Int) { glui.Column([glui.Text("ready")]) }"#,
            vec![style_dep, ("glui", "glui", ui)],
        )];
        let lower = |assets: &mut BTreeMap<_, _>, options: &LowerOptions| {
            lower_bytes("example", &roots, &dependencies, assets, options)
        };
        let mut assets = BTreeMap::from([("img/icon.bin".into(), vec![0, 128, 255])]);
        let original = assets["img/icon.bin"].as_ptr();
        let options = LowerOptions::default();
        let output = lower(&mut assets, &options).unwrap();
        assert!(output.report.is_none());
        assert!(output.bytes.starts_with(b"GLUI\x06"));
        assert_eq!(assets["img/icon.bin"].as_ptr(), original);
        assert_eq!(assets["img/icon.bin"], [0, 128, 255]);
        assert_eq!(Package::decode(&output.bytes).unwrap().assets, assets);

        let forced = LowerOptions {
            force_fragment: true,
            reactivity_report: true,
        };
        let output = lower(&mut assets, &forced).unwrap();
        assert!(output.report.unwrap().contains("forced_fragment"));
        assert_eq!(assets["img/icon.bin"].as_ptr(), original);

        let _ = assets.insert("../bad".into(), vec![]);
        assert!(matches!(
            lower(&mut assets, &options),
            Err(Error::NativeView(_))
        ));
        assert_eq!(assets["img/icon.bin"].as_ptr(), original);
        let _ = assets.remove("../bad");

        // Names count toward the wire size but not the priv/ content budget.
        let _ = assets.insert("x".repeat(glui_bytecode::PACKAGE_BYTES_LIMIT), vec![]);
        assert!(matches!(
            lower(&mut assets, &options),
            Err(Error::NativeView(d)) if d.text == ENCODE_ERROR
        ));
        assert_eq!(assets.len(), 2);
        assert_eq!(assets["img/icon.bin"].as_ptr(), original);
        assert_eq!(assets["img/icon.bin"], [0, 128, 255]);
    }
}
