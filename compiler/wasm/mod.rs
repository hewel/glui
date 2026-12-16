use gleam_core::{
    build::glui_session::{
        CompileSession, DependencyPackage, DependencySnapshot, DiagnosticSpan, ProjectSnapshot,
        SessionDiagnostic,
    },
    config::PackageConfig,
};
use js_sys::{Array, Object, Reflect, Uint8Array};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use wasm_bindgen::prelude::*;

#[derive(Deserialize)]
#[serde(remote = "DependencyPackage")]
struct Package {
    config: PackageConfig,
    files: BTreeMap<String, String>,
}

// Keep the editor's UTF-16 field names local to the JS boundary.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Span {
    start_byte: u32,
    end_byte: u32,
    start_line: u32,
    start_column_utf16: u32,
    end_line: u32,
    end_column_utf16: u32,
}

impl From<DiagnosticSpan> for Span {
    fn from(s: DiagnosticSpan) -> Self {
        Self {
            start_byte: s.start_byte,
            end_byte: s.end_byte,
            start_line: s.start_line,
            start_column_utf16: s.start_column_utf16,
            end_line: s.end_line,
            end_column_utf16: s.end_column_utf16,
        }
    }
}

#[derive(Serialize)]
struct Related {
    path: String,
    span: Span,
    message: Option<String>,
}

#[derive(Serialize)]
struct Diagnostic {
    severity: &'static str,
    phase: &'static str,
    title: String,
    message: String,
    hint: Option<String>,
    path: Option<String>,
    span: Option<Span>,
    related: Vec<Related>,
}

fn diagnostics(items: Vec<SessionDiagnostic>) -> Result<JsValue, JsValue> {
    let result = Array::new();
    for d in items {
        let diagnostic = Diagnostic {
            severity: d.severity,
            phase: d.phase,
            title: d.title,
            message: d.message,
            hint: d.hint,
            path: d.path,
            span: d.span.map(Into::into),
            related: d
                .related
                .into_iter()
                .map(|r| Related {
                    path: r.path,
                    span: r.span.into(),
                    message: r.message,
                })
                .collect(),
        };
        result.push(&diagnostic.serialize(&serde_wasm_bindgen::Serializer::json_compatible())?);
    }
    Ok(result.into())
}

fn invalid_dependency(message: String) -> JsValue {
    diagnostics(vec![SessionDiagnostic {
        severity: "error",
        phase: "parse",
        title: "Invalid dependency package".into(),
        message,
        hint: None,
        path: None,
        span: None,
        related: vec![],
    }])
    .unwrap_or_else(|error| error)
}

#[wasm_bindgen]
pub struct GluiCompiler {
    session: CompileSession,
    assets: BTreeMap<String, Vec<u8>>,
}

#[wasm_bindgen]
impl GluiCompiler {
    /// Supply {config, files} packages in dependency order, as an array or keyed object.
    #[wasm_bindgen(constructor)]
    pub fn new(deps_js: JsValue) -> Result<GluiCompiler, JsValue> {
        let deps = if Array::is_array(&deps_js) {
            deps_js.unchecked_into::<Array>()
        } else if let Some(object) = deps_js.dyn_ref::<Object>() {
            Object::values(object)
        } else {
            return Err(invalid_dependency("Expected an array or object".into()));
        };
        let packages = deps
            .iter()
            .map(|value| Package::deserialize(serde_wasm_bindgen::Deserializer::from(value)))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| invalid_dependency(error.to_string()))?;
        let snapshot = match DependencySnapshot::compile(&packages) {
            Ok(snapshot) => snapshot,
            Err(errors) => return Err(diagnostics(errors)?),
        };
        Ok(Self {
            session: CompileSession::new(snapshot),
            assets: BTreeMap::new(),
        })
    }

    /// Paths are relative to priv/.
    pub fn set_asset(&mut self, path: &str, bytes: &[u8]) {
        self.assets.insert(path.into(), bytes.into());
    }

    pub fn remove_asset(&mut self, path: &str) {
        self.assets.remove(path);
    }

    pub fn clear_assets(&mut self) {
        self.assets.clear();
    }

    /// Compile a complete {"src/module.gleam": source} snapshot by entry module name.
    pub fn compile(&mut self, entry: &str, files_js: JsValue) -> Result<JsValue, JsValue> {
        let project = ProjectSnapshot {
            entry: entry.into(),
            files: serde_wasm_bindgen::from_value(files_js)?,
        };
        let outcome = self
            .session
            .compile(&project, &mut self.assets, &Default::default());
        let result = Object::new();
        Reflect::set(&result, &"ok".into(), &outcome.output.is_some().into())?;
        Reflect::set(
            &result,
            &"diagnostics".into(),
            &diagnostics(outcome.diagnostics)?,
        )?;
        if let Some(output) = outcome.output {
            // A worker must be able to transfer this buffer without detaching linear memory.
            let bytes = Uint8Array::from(output.bytes.as_slice());
            Reflect::set(&result, &"bytes".into(), &bytes)?;
        }
        Ok(result.into())
    }
}
