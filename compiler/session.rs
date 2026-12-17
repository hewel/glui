//! In-memory package analysis and GLUI lowering. Only dependency bodies survive a request.
pub use super::{LowerOptions, LowerOutput};
use crate::{
    Error, Warning,
    analyse::TargetSupport,
    build::{
        ErlangOutput, Mode, Module, NullTelemetry, PackageCompiler, StaleTracker,
        TargetCodegenConfiguration, package_compiler::CheckModuleConflicts,
    },
    config::PackageConfig,
    diagnostic::{Diagnostic, Level},
    error::DefinedModuleOrigin,
    io::{FileSystemWriter, memory::InMemoryFileSystem},
    requirement::Requirement,
    type_::ModuleInterface,
    uid::UniqueIdGenerator,
    warning::WarningEmitter,
};
use camino::{Utf8Path, Utf8PathBuf};
use ecow::EcoString;
use serde::Serialize;
use src_span::{LineNumbers, SrcSpan};
use std::collections::{BTreeMap, HashMap};

const ROOT: &str = "/project";
const MAX_FILES: usize = 128;
const MAX_BYTES: usize = 2 * 1024 * 1024;

#[derive(Debug)]
pub struct DependencyPackage {
    pub config: PackageConfig,
    /// Package-relative src/**/*.gleam sources, without native files.
    pub files: BTreeMap<String, String>,
}

#[derive(Debug)]
pub struct ProjectSnapshot {
    /// Module name, e.g. `showcase`, not a file path.
    pub entry: String,
    pub files: BTreeMap<String, String>,
}

#[derive(Debug)]
pub struct CompileOutcome {
    pub output: Option<LowerOutput>,
    pub diagnostics: Vec<SessionDiagnostic>,
}

#[derive(Debug)]
pub struct SessionDiagnostic {
    pub severity: &'static str,
    pub phase: &'static str,
    pub title: String,
    pub message: String,
    pub hint: Option<String>,
    pub path: Option<String>,
    pub span: Option<DiagnosticSpan>,
    pub related: Vec<RelatedLocation>,
}

// Keep wire constants out of the Rust constructor used by the WASM adapter.
impl Serialize for SessionDiagnostic {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let mut record = serializer.serialize_struct("SessionDiagnostic", 10)?;
        record.serialize_field("schema_version", &1)?;
        record.serialize_field("source", "glui")?;
        record.serialize_field("severity", self.severity)?;
        record.serialize_field("phase", self.phase)?;
        record.serialize_field("title", &self.title)?;
        record.serialize_field("message", &self.message)?;
        record.serialize_field("hint", &self.hint)?;
        record.serialize_field("path", &self.path)?;
        record.serialize_field("span", &self.span)?;
        record.serialize_field("related", &self.related)?;
        record.end()
    }
}

#[derive(Debug, Serialize)]
pub struct RelatedLocation {
    pub path: String,
    pub span: DiagnosticSpan,
    pub message: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct DiagnosticSpan {
    pub start_byte: u32,
    pub end_byte: u32,
    pub start_line: u32,
    pub start_column_utf16: u32,
    pub end_line: u32,
    pub end_column_utf16: u32,
}

#[derive(Debug, Clone, Default)]
struct Analysis {
    ids: UniqueIdGenerator,
    interfaces: imbl::HashMap<EcoString, ModuleInterface>,
    defined: imbl::HashMap<EcoString, DefinedModuleOrigin>,
}

#[derive(Debug)]
pub struct DependencySnapshot {
    analysis: Analysis,
    modules: Vec<Module>,
    root_config: PackageConfig,
}

impl DependencySnapshot {
    /// Packages must be supplied in dependency order. All are importable by the playground.
    pub fn compile(packages: &[DependencyPackage]) -> Result<Self, Vec<SessionDiagnostic>> {
        let mut analysis = Analysis::default();
        let mut modules = Vec::new();
        let mut root_config = PackageConfig {
            name: "playground".into(),
            ..Default::default()
        };
        let mut diagnostics = Diagnostics::default();
        for package in packages {
            let name = &package.config.name;
            let root = Utf8Path::new("/packages").join(name.as_str());
            let compiled = analysis.compile(
                &package.config,
                &root,
                &package.files,
                Mode::Prod,
                &mut diagnostics,
            );
            let Some(compiled) = compiled else {
                return Err(diagnostics.items);
            };
            modules.extend(compiled);
            _ = root_config
                .dependencies
                .insert(name.clone(), Requirement::path(root.as_str()));
        }
        Ok(Self {
            analysis,
            modules,
            root_config,
        })
    }
}

#[derive(Debug)]
pub struct CompileSession {
    dependencies: DependencySnapshot,
}

impl CompileSession {
    pub fn new(dependencies: DependencySnapshot) -> Self {
        Self { dependencies }
    }

    /// `assets` keys are relative to priv/. The caller retains the buffers on every outcome.
    pub fn compile(
        &self,
        project: &ProjectSnapshot,
        assets: &mut BTreeMap<String, Vec<u8>>,
        options: &LowerOptions,
    ) -> CompileOutcome {
        let mut diagnostics = Diagnostics::default();
        // Persistent maps isolate root definitions; the generator shares its counter.
        let output = self
            .dependencies
            .analysis
            .clone()
            .compile(
                &self.dependencies.root_config,
                Utf8Path::new(ROOT),
                &project.files,
                Mode::Dev,
                &mut diagnostics,
            )
            .and_then(|modules| {
                match super::lower_bytes(
                    &project.entry,
                    &modules,
                    &self.dependencies.modules,
                    assets,
                    options,
                ) {
                    Ok(output) => Some(output),
                    Err((phase, error)) => {
                        diagnostics.error(error, phase);
                        None
                    }
                }
            });
        CompileOutcome {
            output,
            diagnostics: diagnostics.items,
        }
    }
}

fn valid_source(path: &str) -> bool {
    path.strip_prefix("src/")
        .and_then(|p| p.strip_suffix(".gleam"))
        .is_some_and(|module| {
            module.split('/').all(|part| {
                let mut bytes = part.bytes();
                bytes.next().is_some_and(|b| b.is_ascii_lowercase())
                    && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
            })
        })
}

impl Analysis {
    fn compile(
        &mut self,
        config: &PackageConfig,
        root: &Utf8Path,
        files: &BTreeMap<String, String>,
        mode: Mode,
        diagnostics: &mut Diagnostics,
    ) -> Option<Vec<Module>> {
        if mode == Mode::Dev
            && (files.len() > MAX_FILES
                || files
                    .values()
                    .try_fold(MAX_BYTES, |left, src| left.checked_sub(src.len()))
                    .is_none())
        {
            diagnostics.invalid(
                "Projects may contain at most 128 files and 2 MiB of source.",
                None,
            );
            return None;
        }
        let io = InMemoryFileSystem::new();
        for (path, src) in files {
            if !valid_source(path) {
                diagnostics.invalid("Expected a relative src/ path with a valid Gleam module name and .gleam extension.", Some(path.clone()));
                return None;
            }
            if let Err(error) = io.write(&root.join(path), src) {
                diagnostics.error(error, "parse");
                return None;
            }
        }
        let target = TargetCodegenConfiguration::Erlang {
            app_file: None,
            output: ErlangOutput::Binary,
        };
        let mut compiler = PackageCompiler::new(
            config,
            mode,
            root,
            Utf8Path::new("/build/out"),
            Utf8Path::new("/build"),
            &target,
            self.ids.clone(),
            io,
        );
        compiler.perform_codegen = false;
        compiler.write_metadata = false;
        compiler.copy_native_files = false;
        compiler.write_entrypoint = false;
        compiler.target_support = if mode == Mode::Dev {
            compiler.check_module_conflicts = CheckModuleConflicts::Check;
            TargetSupport::Enforced
        } else {
            TargetSupport::NotEnforced
        };
        let (warnings, buffer) = WarningEmitter::vector();
        let result = compiler
            .compile(
                &warnings,
                &mut self.interfaces,
                &mut self.defined,
                &mut StaleTracker::default(),
                &mut Default::default(),
                &NullTelemetry,
            )
            .into_result();
        for warning in buffer.take() {
            let phase = if matches!(warning, Warning::Type { .. }) {
                "type"
            } else {
                "parse"
            };
            diagnostics.push(warning.to_diagnostic(), phase);
        }
        match result {
            Ok(compiled) => Some(compiled.modules),
            Err(error) => {
                let phase = if matches!(error, Error::Parse { .. }) {
                    "parse"
                } else {
                    "type"
                };
                diagnostics.error(error, phase);
                None
            }
        }
    }
}

#[derive(Default)]
struct Diagnostics {
    items: Vec<SessionDiagnostic>,
    lines: HashMap<Utf8PathBuf, LineNumbers>,
}

fn display_path(path: &Utf8Path) -> String {
    path.strip_prefix(ROOT).unwrap_or(path).to_string()
}

impl Diagnostics {
    fn invalid(&mut self, message: &str, path: Option<String>) {
        self.items.push(SessionDiagnostic {
            severity: "error",
            phase: "parse",
            title: "Invalid project source".into(),
            message: message.into(),
            hint: None,
            path,
            span: None,
            related: vec![],
        });
    }

    fn error(&mut self, error: Error, phase: &'static str) {
        for diagnostic in error.to_diagnostics() {
            self.push(diagnostic, phase);
        }
    }

    fn span(&mut self, path: &Utf8Path, src: &str, span: SrcSpan) -> DiagnosticSpan {
        let lines = self
            .lines
            .entry(path.to_owned())
            .or_insert_with(|| LineNumbers::new(src));
        let start = lines.line_and_utf16_column_number(span.start);
        let end = lines.line_and_utf16_column_number(span.end);
        DiagnosticSpan {
            start_byte: span.start,
            end_byte: span.end,
            start_line: start.line - 1,
            start_column_utf16: start.column - 1,
            end_line: end.line - 1,
            end_column_utf16: end.column - 1,
        }
    }

    fn push(&mut self, diagnostic: Diagnostic, phase: &'static str) {
        let item = self.convert(diagnostic, phase);
        self.items.push(item);
    }

    fn convert(&mut self, diagnostic: Diagnostic, phase: &'static str) -> SessionDiagnostic {
        let mut item = SessionDiagnostic {
            severity: match diagnostic.level {
                Level::Error => "error",
                Level::Warning => "warning",
            },
            phase,
            title: diagnostic.title,
            message: diagnostic.text,
            hint: diagnostic.hint,
            path: None,
            span: None,
            related: vec![],
        };
        if let Some(location) = diagnostic.location {
            item.path = Some(display_path(&location.path));
            item.span = Some(self.span(&location.path, &location.src, location.label.span));
            if let Some(label) = location.label.text
                && !label.is_empty()
            {
                if !item.message.is_empty() {
                    item.message.push('\n');
                }
                item.message.push_str(&label);
            }
            for extra in location.extra_labels {
                let (src, path) = extra
                    .src_info
                    .as_ref()
                    .map_or((&location.src, &location.path), |(src, path)| (src, path));
                item.related.push(RelatedLocation {
                    path: display_path(path),
                    span: self.span(path, src, extra.label.span),
                    message: extra.label.text,
                });
            }
        }
        item
    }
}

impl SessionDiagnostic {
    pub(super) fn from_diagnostic(diagnostic: Diagnostic, phase: &'static str) -> Self {
        Diagnostics::default().convert(diagnostic, phase)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glui_bytecode::Package;
    use std::{
        fs, panic,
        path::Path,
        sync::{OnceLock, mpsc},
        thread,
        time::Instant,
    };

    type Assets = BTreeMap<String, Vec<u8>>;
    type Case = Box<dyn FnOnce(&CompileSession) + Send>;

    fn repo() -> &'static Path {
        Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../.."))
    }

    fn dependency(path: &str) -> DependencyPackage {
        fn collect(root: &Path, dir: &Path, files: &mut BTreeMap<String, String>) {
            for entry in fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    collect(root, &path, files);
                } else if path.extension().is_some_and(|ext| ext == "gleam") {
                    let key = path
                        .strip_prefix(root)
                        .unwrap()
                        .to_str()
                        .unwrap()
                        .replace('\\', "/");
                    _ = files.insert(key, fs::read_to_string(path).unwrap());
                }
            }
        }
        let root = repo().join(path);
        let config = toml::from_str(&fs::read_to_string(root.join("gleam.toml")).unwrap()).unwrap();
        let mut files = BTreeMap::new();
        collect(&root, &root.join("src"), &mut files);
        DependencyPackage { config, files }
    }

    // Gleam's types contain Arc<RefCell<_>>. Keep the single snapshot on its owning
    // thread, sending test cases to it instead of sharing typed ASTs between threads.
    fn with_session(test: fn(&CompileSession)) {
        static CASES: OnceLock<mpsc::Sender<Case>> = OnceLock::new();
        let cases = CASES.get_or_init(|| {
            let (tx, rx) = mpsc::channel::<Case>();
            let _worker = thread::Builder::new()
                .stack_size(16 * 1024 * 1024)
                .spawn(move || {
                    let packages = [
                        dependency("examples/build/packages/gleam_stdlib"),
                        dependency("packages/glui"),
                        dependency("packages/glui_shadcn"),
                    ];
                    let start = Instant::now();
                    let session =
                        CompileSession::new(DependencySnapshot::compile(&packages).unwrap());
                    println!("GLUI dependency analysis: {:?}", start.elapsed());
                    drop(packages);
                    for case in rx {
                        case(&session);
                    }
                })
                .unwrap();
            tx
        });
        let (tx, rx) = mpsc::channel();
        cases
            .send(Box::new(move |session| {
                let result = panic::catch_unwind(panic::AssertUnwindSafe(|| test(session)));
                tx.send(result).unwrap();
            }))
            .unwrap();
        if let Err(error) = rx.recv().unwrap() {
            panic::resume_unwind(error);
        }
    }

    fn example(entry: &str, modules: &[&str]) -> ProjectSnapshot {
        let files = modules
            .iter()
            .map(|name| {
                let path = format!("src/{name}.gleam");
                let src = fs::read_to_string(repo().join("examples").join(&path)).unwrap();
                (path, src)
            })
            .collect();
        ProjectSnapshot {
            entry: entry.into(),
            files,
        }
    }

    fn success(
        session: &CompileSession,
        project: &ProjectSnapshot,
        assets: &mut Assets,
    ) -> Vec<u8> {
        let result = session.compile(project, assets, &LowerOptions::default());
        result
            .output
            .unwrap_or_else(|| panic!("{:#?}", result.diagnostics))
            .bytes
    }

    fn showcase() -> ProjectSnapshot {
        example(
            "showcase",
            &[
                "showcase",
                "showcase/data_section",
                "showcase/forms",
                "showcase/menus",
                "showcase/navigation",
                "showcase/overlays",
                "showcase/overview",
                "showcase/pickers",
                "showcase/state",
            ],
        )
    }

    #[test]
    fn counter_and_showcase() {
        with_session(|session| {
            let counter = example("counter", &["counter"]);
            let mut assets = Assets::new();
            let start = Instant::now();
            let bytes = success(session, &counter, &mut assets);
            println!(
                "GLUI counter with cached dependencies: {:?}",
                start.elapsed()
            );
            assert!(bytes.starts_with(b"GLUI\x08"));
            assert_eq!(
                Package::decode(&bytes).unwrap().symbols.messages,
                ["Decrement", "Increment", "Reset"]
            );
            let bytes = success(session, &showcase(), &mut assets);
            assert!(
                Package::decode(&bytes)
                    .unwrap()
                    .namespace
                    .ends_with(".showcase")
            );
        });
    }

    #[test]
    fn folds_motion_helpers_and_interns_clips_independently_of_playback() {
        use glui_bytecode::{
            ClipRef, KeyValueSpec as V, OriginSpec, PlaybackSpec, StyleValue::*, TimingSpec,
        };
        with_session(|session| {
            let project = ProjectSnapshot {
                entry: "main".into(),
                files: BTreeMap::from([(
                    "src/main.gleam".into(),
                    r#"import glui
import glui/motion as m
import glui/style as s
pub fn init() { 0 }
pub fn update(model: Int, _msg: Int) { model }
fn spin() -> m.Clip {
  m.clip(from: [m.rotate(5), m.rotate(0)], steps: [
    m.step(to: [m.rotate(360)], over: m.Tween(400, m.Linear)),
  ])
}
pub fn view(_model: Int) {
  glui.column([
    glui.column([]) |> glui.style([s.animate(spin(), playback: m.Once(2))]),
    glui.keyed_list([1, 2], fn(id) { id }, fn(_) { glui.text("row") })
      |> glui.style([
        s.flip(over: m.Spring(220)),
        s.reveal(open: True, axis: s.Horizontal, over: m.Spring(120)),
      ]),
  ]) |> glui.style([
    s.transform_origin(s.AnchorOrigin),
    s.reveal(open: False, axis: s.Vertical, over: m.Spring(100)),
    s.collapse(open: True, over: m.Spring(130)),
    s.enter_from([m.opacity(0), m.scale(80), m.translate_percent(100, -50)], over: m.Spring(90)),
    s.exit_to([m.bg_token("panel"), m.translate_inline_percent(-100)], over: m.Spring(70)),
    s.animate(spin(), playback: m.DecorativeLoop),
  ])
}"#
                    .into(),
                )]),
            };
            let bytes = success(session, &project, &mut Assets::new());
            let template = Package::decode(&bytes).unwrap().template;
            assert_eq!(template.keyframes.len(), 1);
            let clip = &template.keyframes[0];
            assert_eq!(clip.initial, [V::Rotate(0)]);
            assert_eq!(clip.steps[0].values, [V::Rotate(360)]);
            let values: Vec<_> = template
                .styles
                .iter()
                .flat_map(|s| &s.declarations)
                .map(|d| &d.value)
                .collect();
            for expected in [
                TransformOrigin(OriginSpec::Anchor),
                EnterFrom(V::Opacity(0), TimingSpec::Spring(90)),
                EnterFrom(V::Scale(80), TimingSpec::Spring(90)),
                EnterFrom(V::TranslatePercent(100, -50), TimingSpec::Spring(90)),
                ExitTo(V::TranslateInlinePercent(-100), TimingSpec::Spring(70)),
                ExitTo(V::BgToken("panel".into()), TimingSpec::Spring(70)),
                Animation(ClipRef::Static(0), PlaybackSpec::Once(2)),
                Animation(ClipRef::Static(0), PlaybackSpec::DecorativeLoop),
                Flip(TimingSpec::Spring(220)),
                Reveal(
                    true,
                    glui_bytecode::RevealAxisSpec::Horizontal,
                    TimingSpec::Spring(120),
                ),
                Reveal(
                    false,
                    glui_bytecode::RevealAxisSpec::Vertical,
                    TimingSpec::Spring(100),
                ),
                Collapse(true, TimingSpec::Spring(130)),
            ] {
                assert!(
                    values.contains(&&expected),
                    "{expected:?} missing in {values:?}"
                );
            }
        });
    }

    #[test]
    fn folds_transition_constants_around_dynamic_style_runs() {
        use glui_bytecode::{
            BezierSpec, Content, EasingSpec, Modifier, MotionProperty::*, Style, StyleSource,
            StyleValue::*, TimingSpec::*,
        };
        with_session(|session| {
            let project = ProjectSnapshot {
                entry: "main".into(),
                files: BTreeMap::from([
                    (
                        "src/tokens.gleam".into(),
                        r#"import glui/motion as m
pub const curve = m.CubicBezier(0.25, -0.5, 0.8, 1.25)
pub const feedback = m.Tween(130, curve)"#
                            .into(),
                    ),
                    (
                        "src/main.gleam".into(),
                        r#"import glui
import glui/motion as m
import glui/style as s
import tokens
pub fn init() { 20 }
pub fn update(model: Int, _msg: Int) { model }
pub fn view(ms: Int) {
  glui.column([]) |> glui.style([
    s.transitions([m.Opacity, m.Scale], over: tokens.feedback),
    s.transition(m.Scale, over: m.Spring(90)),
    s.transition_delay([m.Opacity], milliseconds: ms),
    s.transition_delay([m.Scale], milliseconds: 25),
    s.transition(m.Translate, over: m.Tween(100, m.CubicBezier(0.25, -0.5, 0.8, 1.25))),
    s.translate_inline(14),
    s.translate_percent(-100, 50),
    s.translate_inline_percent(25),
  ])
}"#
                        .into(),
                    ),
                ]),
            };
            let bytes = success(session, &project, &mut Assets::new());
            let template = Package::decode(&bytes).unwrap().template;
            let site = &template.subs[0].sites[0];
            let Content::Element { style, .. } = site.content else {
                panic!("expected static element")
            };
            let [
                Modifier::Style(StyleSource::Dynamic(_)),
                Modifier::Style(StyleSource::Static(last)),
            ] = site.modifiers.as_slice()
            else {
                panic!("unexpected style order: {:?}", site.modifiers)
            };
            let curve = EasingSpec::CubicBezier(BezierSpec::new(0.25, -0.5, 0.8, 1.25).unwrap());
            let mut first = Style::default();
            first.push(Default::default(), Transition(Opacity, Tween(130, curve)));
            first.push(Default::default(), Transition(Scale, Spring(90)));
            assert_eq!(template.styles[style], first);
            let mut expected = Style::default();
            expected.push(Default::default(), TransitionDelay(Scale, 25));
            expected.push(Default::default(), Transition(Translate, Tween(100, curve)));
            expected
                .property(Default::default(), "translate_inline", [14, 0, 0, 0])
                .unwrap();
            expected
                .property(Default::default(), "translate_percent", [-100, 50, 0, 0])
                .unwrap();
            expected
                .property(Default::default(), "translate_inline_percent", [25, 0, 0, 0])
                .unwrap();
            assert_eq!(template.styles[*last], expected);
        });
    }

    #[test]
    fn shadcn_button_lowers_to_a_native_template_element() {
        with_session(|session| {
            let project = ProjectSnapshot {
                entry: "main".into(),
                files: BTreeMap::from([(
                    "src/main.gleam".into(),
                    r#"import glui
import glui_shadcn/button
pub type Msg { Save }
pub fn init() { 0 }
pub fn update(model: Int, _msg: Msg) { model }
pub fn view(_model: Int) { glui.column([button.button("Save", Save)]) }"#
                        .into(),
                )]),
            };
            let bytes = success(session, &project, &mut Assets::new());
            let package = Package::decode(&bytes).unwrap();
            assert!(matches!(
                package.template.subs[0].sites[1].content,
                glui_bytecode::Content::Element {
                    kind: glui_bytecode::Kind::Button,
                    ..
                }
            ));
        });
    }

    #[test]
    fn asset_replacement_preserves_caller_buffers() {
        with_session(|session| {
            let project = showcase();
            let dir = repo().join("examples/priv/assets");
            let mut assets: Assets = fs::read_dir(dir)
                .unwrap()
                .map(|entry| {
                    let entry = entry.unwrap();
                    (
                        format!("assets/{}", entry.file_name().to_str().unwrap()),
                        fs::read(entry.path()).unwrap(),
                    )
                })
                .collect();
            let key = "assets/tidal-chart.svg";
            let ptr = assets[key].as_ptr();
            let bytes = success(session, &project, &mut assets);
            assert_eq!(assets[key].as_ptr(), ptr);
            let first = Package::decode(&bytes).unwrap();
            assert_eq!(first.assets, assets);
            *assets.get_mut(key).unwrap() = b"<svg/>".to_vec();
            let ptr = assets[key].as_ptr();
            let bytes = success(session, &project, &mut assets);
            assert_eq!(assets[key].as_ptr(), ptr);
            let second = Package::decode(&bytes).unwrap();
            assert_ne!(first.assets[key], second.assets[key]);
            assert_eq!(second.assets[key], b"<svg/>");
            assert_eq!(second.assets, assets);
            _ = assets.insert("../outside".into(), vec![1]);
            let result = session.compile(&project, &mut assets, &Default::default());
            assert!(result.output.is_none());
            assert!(
                result
                    .diagnostics
                    .iter()
                    .any(|d| d.phase == "bundle" && d.severity == "error")
            );
            assert_eq!(assets[key].as_ptr(), ptr);
            assert_eq!(assets["../outside"], [1]);
        });
    }

    fn project() -> ProjectSnapshot {
        ProjectSnapshot {
            entry: "main".into(),
            files: BTreeMap::from([
                (
                    "src/main.gleam".into(),
                    r#"import glui
import helper
pub fn init() { helper.value() }
pub fn update(model: Int, _message: Int) { model }
pub fn view(_model: Int) { glui.Column([glui.Text("ready")]) }"#
                        .into(),
                ),
                (
                    "src/helper.gleam".into(),
                    "pub fn value() -> Int { 41 }".into(),
                ),
            ]),
        }
    }

    #[test]
    fn edits_deletion_and_recovery() {
        with_session(|session| {
            let mut project = project();
            let mut assets = Assets::new();
            let before = success(session, &project, &mut assets);
            let path = "src/helper.gleam";
            *project.files.get_mut(path).unwrap() = "pub fn value() -> Int { 42 }".into();
            let after = success(session, &project, &mut assets);
            assert_ne!(before, after);
            let helper = project.files.remove(path).unwrap();
            let failed = session.compile(&project, &mut assets, &Default::default());
            assert!(failed.output.is_none());
            assert!(failed.diagnostics.iter().any(|d| d.severity == "error"
                && d.phase == "type"
                && d.path.as_deref() == Some("src/main.gleam")
                && d.span.is_some()));
            _ = project.files.insert(path.into(), helper);
            assert_eq!(success(session, &project, &mut assets), after);
        });
    }

    #[test]
    fn source_boundaries() {
        with_session(|session| {
            let reject = |project: &ProjectSnapshot| {
                let result = session.compile(project, &mut Assets::new(), &Default::default());
                assert!(result.output.is_none());
                assert!(
                    result
                        .diagnostics
                        .iter()
                        .any(|d| d.severity == "error" && d.title == "Invalid project source")
                );
            };
            let mut project = project();
            for path in [
                "../evil.gleam",
                "/abs.gleam",
                "src/../escape.gleam",
                "src//bad.gleam",
                "src/.hidden/bad.gleam",
                "src/a\\bad.gleam",
                "src/a.txt",
            ] {
                _ = project.files.insert(path.into(), String::new());
                reject(&project);
                _ = project.files.remove(path);
            }
            let remaining = MAX_BYTES - project.files.values().map(String::len).sum::<usize>();
            project
                .files
                .get_mut("src/main.gleam")
                .unwrap()
                .push_str(&" ".repeat(remaining));
            for i in 2..MAX_FILES {
                _ = project
                    .files
                    .insert(format!("src/m{i}.gleam"), String::new());
            }
            _ = success(session, &project, &mut Assets::new());
            _ = project
                .files
                .insert("src/extra.gleam".into(), String::new());
            reject(&project);
            _ = project.files.remove("src/extra.gleam");
            project.files.get_mut("src/main.gleam").unwrap().push(' ');
            reject(&project);
        });
    }

    #[test]
    fn diagnostics_follow_the_current_submodule() {
        with_session(|session| {
            let mut project = project();
            let path = "src/helper.gleam";
            let mut compile = |src: &str| {
                *project.files.get_mut(path).unwrap() = src.into();
                session.compile(&project, &mut Assets::new(), &Default::default())
            };
            let bad = "pub fn value() {\r\n  #(\"中文😀\", missing)\r\n}";
            let result = compile(bad);
            assert!(result.output.is_none());
            let error = result
                .diagnostics
                .iter()
                .find(|d| d.path.as_deref() == Some(path) && d.severity == "error")
                .unwrap();
            assert_eq!(error.phase, "type");
            let offset = bad.find("missing").unwrap() as u32;
            assert_eq!(
                error.span,
                Some(DiagnosticSpan {
                    start_byte: offset,
                    end_byte: offset + 7,
                    start_line: 1,
                    start_column_utf16: 12,
                    end_line: 1,
                    end_column_utf16: 19,
                })
            );
            let parse = compile("pub fn value( {");
            assert!(parse.output.is_none());
            assert!(
                parse
                    .diagnostics
                    .iter()
                    .any(|d| d.phase == "parse" && d.path.as_deref() == Some(path))
            );
            let warning = compile("pub fn value() { let unused = 1\n 42 }");
            assert!(warning.output.is_some());
            assert!(
                warning
                    .diagnostics
                    .iter()
                    .any(|d| d.severity == "warning" && d.path.as_deref() == Some(path))
            );
            let clean = compile("pub fn value() { 42 }");
            assert!(clean.output.is_some());
            assert!(
                clean
                    .diagnostics
                    .iter()
                    .all(|d| d.path.as_deref() != Some(path))
            );
            let lower = session.compile(
                &ProjectSnapshot {
                    entry: "helper".into(),
                    ..project
                },
                &mut Assets::new(),
                &Default::default(),
            );
            assert!(lower.output.is_none());
            assert!(
                lower
                    .diagnostics
                    .iter()
                    .any(|d| d.phase == "lower" && d.path.as_deref() == Some(path))
            );
        });
    }

    #[test]
    fn multiline_and_cross_file_labels() {
        use crate::diagnostic::{ExtraLabel, Label, Location};
        let mut diagnostics = Diagnostics::default();
        diagnostics.push(
            Diagnostic {
                title: "Conflict".into(),
                text: String::new(),
                level: Level::Error,
                hint: None,
                location: Some(Location {
                    path: "/project/src/main.gleam".into(),
                    src: "中文😀\r\n😀x".into(),
                    label: Label {
                        span: SrcSpan::new(6, 16),
                        text: None,
                    },
                    extra_labels: vec![ExtraLabel {
                        src_info: Some(("a\r\n中文😀x".into(), "/project/src/helper.gleam".into())),
                        label: Label {
                            span: SrcSpan::new(13, 14),
                            text: Some("first".into()),
                        },
                    }],
                }),
            },
            "type",
        );
        let item = diagnostics.items.pop().unwrap();
        assert_eq!(
            item.span,
            Some(DiagnosticSpan {
                start_byte: 6,
                end_byte: 16,
                start_line: 0,
                start_column_utf16: 2,
                end_line: 1,
                end_column_utf16: 2,
            })
        );
        let related = &item.related[0];
        assert_eq!(related.path, "src/helper.gleam");
        assert_eq!(related.message.as_deref(), Some("first"));
        assert_eq!(
            related.span,
            DiagnosticSpan {
                start_byte: 13,
                end_byte: 14,
                start_line: 1,
                start_column_utf16: 4,
                end_line: 1,
                end_column_utf16: 5,
            }
        );
    }
}
