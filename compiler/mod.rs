use crate::{
    Error,
    ast::{TypedConstant as Constant, TypedStatement},
    build::Module,
    diagnostic::{Diagnostic, Label, Level, Location},
    io::FileSystemWriter,
    strings::convert_string_escape_chars,
};
use camino::Utf8Path;
use gleam_ui_bytecode::{Package, Utility, ViewTag, Window};
use num_traits::ToPrimitive;
use src_span::SrcSpan;

mod bundle;
mod dev;
pub(super) use dev::compile;
mod lower;
mod view;

type Result<T, E = (SrcSpan, &'static str)> = std::result::Result<T, E>;

fn diagnostic(module: &Module, (span, reason): (SrcSpan, &'static str)) -> Error {
    if std::env::var_os("GLEAM_UI_DIAGNOSTICS").is_some() {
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
                "source": "gleam-ui", "severity": 1, "file": format!("src/{}.gleam", module.name),
                "line": line, "character": column, "message": reason
            })
        );
    }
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
    let entry = roots
        .iter()
        .find(|m| m.name == name)
        .ok_or_else(|| Error::ModuleDoesNotExist {
            module: name.into(),
            suggestion: None,
        })?;
    let modules: Vec<_> = roots.iter().chain(dependencies).collect();
    let start = SrcSpan::new(0, 0);
    for (module_name, type_name, abi) in [
        ("ui", "Node", ViewTag::ABI),
        ("lusx/style", "Style", Utility::ABI),
    ] {
        let compatible = modules
            .iter()
            .find(|m| m.name == module_name)
            .and_then(|m| {
                m.ast
                    .definitions
                    .custom_types
                    .iter()
                    .find(|t| t.name == type_name)
            })
            .is_some_and(|t| {
                t.constructors
                    .iter()
                    .map(|c| (c.name.as_str(), c.arguments.len()))
                    .eq(abi.iter().copied())
            });
        if !compatible {
            return Err(diagnostic(
                entry,
                (
                    start,
                    "This app requires a matching gleam_ui package (ui.Node and lusx/style.Style).",
                ),
            ));
        }
    }
    let view = entry
        .ast
        .definitions
        .functions
        .iter()
        .find(|f| {
            f.name.as_ref().is_some_and(|(_, name)| name == "view") && f.publicity.is_public()
        })
        .ok_or_else(|| diagnostic(entry, (start, "Export a view(model) function.")))?;
    let (root, scoped) = match view.body.last() {
        Some(TypedStatement::Expression(root)) => (root, view.body.len() > 1),
        Some(TypedStatement::Use(use_)) => (&*use_.call, true),
        Some(TypedStatement::Assignment(a)) => (&a.value, true),
        _ => {
            return Err(diagnostic(
                entry,
                (view.location, "view must end with a UI expression."),
            ));
        }
    };
    let ir = view::View::analyze(root, scoped, &modules).map_err(|e| diagnostic(entry, e))?;
    let (template, slots) = ir.emit();
    let mut source = entry;
    let program = lower::program(&modules, entry, view, &slots, &mut source)
        .map_err(|e| diagnostic(source, e))?;
    let window = window(entry).map_err(|e| diagnostic(entry, e))?;
    let package = Package {
        namespace: format!("{}.{}", entry.ast.type_info.package, name.replace('/', ".")),
        permissions: bundle::permissions(entry).map_err(|e| diagnostic(entry, e))?,
        symbols: bundle::symbols(entry, &modules, view),
        assets: bundle::assets(out).map_err(|reason| diagnostic(entry, (start, reason)))?,
        window,
        template,
        program,
    };
    let bytes = package
        .encode()
        .map_err(|_| diagnostic(entry, (view.location, "Cannot encode native package.")))?;
    io.write_bytes(&out.join("application.gui"), &bytes)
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
