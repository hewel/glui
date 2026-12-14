use crate::{
    Error,
    ast::{TypedConstant as Constant, TypedStatement},
    build::Module,
    diagnostic::{Diagnostic, Label, Level, Location},
    io::FileSystemWriter,
    strings::convert_string_escape_chars,
};
use camino::Utf8Path;
use glui_bytecode::{Package, Window};
use num_traits::ToPrimitive;
use src_span::SrcSpan;

mod bundle;
mod dev;
pub(super) use dev::compile;
mod lower;
mod report;
mod view;

type Result<T, E = (SrcSpan, &'static str)> = std::result::Result<T, E>;

fn diagnostic(module: &Module, (span, reason): (SrcSpan, &'static str)) -> Error {
    if std::env::var_os("GLUI_DIAGNOSTICS").is_some() {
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
    let fallback = if std::env::var_os("GLUI_FORCE_FRAGMENT").is_some_and(|v| v == "1") {
        Some("forced_fragment")
    } else {
        scoped.then_some("scoped_view")
    };
    let ir = view::View::analyze(root, fallback, &modules).map_err(|e| diagnostic(entry, e))?;
    let destination = std::env::var("GLUI_REACTIVITY_REPORT").ok();
    let mut report = destination.as_ref().map(|_| report::Report::default());
    let (template, slots) = ir.emit(report.as_mut());
    let mut source = entry;
    let program = lower::program(&modules, entry, view, &slots, &mut source, report.as_mut())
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
    if let (Some(destination), Some(report)) = (destination, report) {
        let path = Utf8Path::new(&destination);
        let json = report.json(entry, &package.template, &package.program.slots);
        if destination == "-" || destination == "1" {
            eprintln!("{json}");
        } else if path.is_absolute() {
            io.write(path, &json.to_string())?;
        } else {
            return Err(diagnostic(
                entry,
                (
                    start,
                    "GLUI_REACTIVITY_REPORT requires an absolute file path or - for stderr.",
                ),
            ));
        }
    }
    io.write_bytes(&out.join("application.glui"), &bytes)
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
