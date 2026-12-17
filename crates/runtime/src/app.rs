use anyhow::{Context, Result, ensure};
use effects::{NativeEffects as Effects, NativeExt};
use glui_bytecode::{Kind, Package};
use glui_runtime_core::app::*;
use std::path::Path;
type App = glui_runtime_core::app::App<effects::Workers>;
mod access;
pub(crate) mod effects;
mod inspector;
mod renderer;
mod smoke;
mod telemetry;
mod trace;
mod window;
mod input {
    pub(crate) use glui_runtime_core::app::input::*;
    #[cfg(test)]
    mod tests;
}
#[cfg(test)]
mod branch {
    pub(in crate::app) mod tests;
    use super::*;
}
#[cfg(test)]
mod budget {
    pub(in crate::app) use glui_runtime_core::app::budget::*;
    mod tests {
        mod differential;
    }
}
#[cfg(test)]
mod children;
#[cfg(test)]
mod derived;
#[cfg(test)]
mod transaction;
#[cfg(test)]
use crate::time::Duration;
#[cfg(test)]
use glui_bytecode::{Content, FragmentShape, SlotInput, SlotKind};
#[cfg(test)]
use glui_vm::{Value, Vm};
#[cfg(test)]
use std::rc::Rc;
#[cfg(test)]
use trace::TraceTest;
pub(super) fn run(
    package: Package,
    dev: Option<crate::dev::Updates>,
    hosts: crate::HostRegistry,
    mut options: crate::RunOptions,
) -> Result<()> {
    let effects = Effects::new(&package.namespace)?.with_hosts(hosts);
    let mut app = App::new(package, None, 1, effects, "main", trace::from_env())?;
    app.register_fonts(std::mem::take(&mut options.fonts));
    app.set_dev_bindings(options.dev_bindings);
    if dev.is_some() || std::env::var_os("GLUI_INSPECT").is_some_and(|v| inspect_enabled(&v)) {
        app.enable_tools();
    }
    window::run(app, dev, options)
}

fn inspect_enabled(value: &std::ffi::OsStr) -> bool {
    !value.is_empty() && value != "0" && !value.eq_ignore_ascii_case("false")
}

#[test]
fn inspect_opt_out_values() {
    for value in ["", "0", "false", "FALSE"] {
        assert!(!inspect_enabled(value.as_ref()));
    }
    assert!(inspect_enabled("1".as_ref()));
}

pub(super) enum Headless<'a> {
    Smoke(Option<&'a Path>),
    Inspect,
    Snapshot(&'a Path),
    Bench,
}

pub(super) fn headless(
    package: Package,
    path: Option<&Path>,
    mode: Headless<'_>,
    hosts: crate::HostRegistry,
    fonts: Vec<crate::Blob<u8>>,
) -> Result<()> {
    let temp = tempfile::tempdir()?;
    let storage = std::env::var_os("GLUI_SMOKE_DIR").map(std::path::PathBuf::from);
    let storage = storage.as_deref().unwrap_or(temp.path());
    let effects = Effects::at(&package.namespace, storage)?.with_hosts(hosts);
    let mut app = App::new(package, None, 1, effects, "main", trace::from_env())?;
    app.register_fonts(fonts);
    smoke::run(app, path, storage, mode)
}

fn export_trace(app: &App) -> Result<()> {
    // Explicit local export: never copy application data to a system clipboard.
    let path = std::env::var_os("GLUI_TRACE_FILE")
        .context("Set GLUI_TRACE_FILE to the DevTools trace.json path before starting dev.")?;
    let path = std::path::Path::new(&path);
    ensure!(
        path.file_name().is_some_and(|name| name == "trace.json"),
        "trace path must end in trace.json"
    );
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::Path::new("."));
    std::fs::create_dir_all(dir)?;
    let temp = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer(temp.as_file(), &app.inspect())?;
    temp.persist(path)?;
    eprintln!("Glui: exported {}", path.display());
    Ok(())
}

#[cfg(test)]
mod paint_workloads;
