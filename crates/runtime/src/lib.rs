use std::{io::Read, path::Path};

use anyhow::{Context, Result, bail, ensure};
pub use app::effects::{HostCancellation, HostError, HostRegistry};
pub use glui_bytecode::Package;

mod app;
mod dev;
mod diagnostics;
mod distribution;
mod resources;
mod staging;

fn dump(package: &Package) {
    let Package {
        template,
        program,
        window,
        ..
    } = package;
    println!(
        "GLUI v4: {} ({}×{}), {} sites, {} styles, {} bindings",
        window.title,
        window.width,
        window.height,
        template.sites.len(),
        template.styles.len(),
        program.slots.len()
    );
    for (index, site) in template.sites.iter().enumerate() {
        println!("site {index}: parent={:?} {:?}", site.parent, site.content);
    }
    for (slot, binding) in program.slots.iter().enumerate() {
        let reads = match &binding.reads {
            Some(fields) if fields.is_empty() => "constant".to_string(),
            Some(fields) => format!("fields {fields:?}"),
            None => "whole model".to_string(),
        };
        println!("slot {slot}: fn {} ({reads})", binding.function);
    }
    for (id, fun) in program.functions.iter().enumerate() {
        println!(
            "fn {id} {}/{} [{} registers]",
            fun.name, fun.arity, fun.registers
        );
        let mut locations = fun.locations.iter().peekable();
        for (pc, op) in fun.code.iter().enumerate() {
            while let Some((_, location)) =
                locations.next_if(|(offset, _)| usize::from(*offset) == pc)
            {
                println!("       {location}");
            }
            println!("  {pc:04} {op:?}");
        }
    }
}

/// Decode a size-limited `.glui` file.
pub fn load(path: &Path) -> Result<Package> {
    let file = std::fs::File::open(path).with_context(|| format!("opening {}", path.display()))?;
    let meta = file.metadata()?;
    let limit = (glui_bytecode::PACKAGE_BYTES_LIMIT + glui_bytecode::HEADER.len()) as u64;
    ensure!(
        meta.is_file() && meta.len() <= limit,
        "not a regular GLUI file within the 64 MiB limit"
    );
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    file.take(limit + 1).read_to_end(&mut bytes)?;
    Package::decode(&bytes).map_err(anyhow::Error::msg)
}

fn application(path: Option<&Path>) -> Result<Package> {
    if let Some(path) = path {
        return load(path);
    }
    if let Some(bytes) = distribution::embedded()? {
        return Package::decode(&bytes).map_err(anyhow::Error::msg);
    }
    let sibling = std::env::current_exe()?.with_extension("glui");
    ensure!(sibling.is_file(), USAGE);
    load(&sibling)
}

const USAGE: &str = "usage: glui FILE.glui [--smoke [SCENARIO] | --dump | --inspect | --snapshot PNG | --bench | --diagnostics]";

/// Run a decoded package on the desktop main thread. Secondary windows share
/// the same operations, subject to the package's explicit permissions.
pub fn run(package: Package, hosts: HostRegistry) -> Result<()> {
    app::run(package, None, hosts)
}

/// Run a `.glui` file headlessly with a smoke scenario. Use `await_idle` in
/// the scenario to wait for asynchronous callbacks before asserting results.
pub fn smoke(path: &Path, scenario: &Path, hosts: HostRegistry) -> Result<()> {
    app::headless(
        load(path)?,
        Some(path),
        app::Headless::Smoke(Some(scenario)),
        hosts,
    )
}

/// Run the standard runtime CLI with these operations, including on dev reload.
pub fn cli(hosts: HostRegistry) -> Result<()> {
    diagnostics::install();
    let embedded = distribution::embedded()?;
    if embedded.is_none()
        && let Some(result) = distribution::command()
    {
        return result;
    }
    let mut args = std::env::args_os().skip(1).peekable();
    if embedded.is_some() && args.peek().is_some_and(|a| a == "--version") {
        args.next();
        ensure!(args.next().is_none(), USAGE);
        println!("glui {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if embedded.is_none() && args.peek().is_some_and(|a| a == "--dev") {
        args.next();
        let binary = args.next().context(USAGE)?;
        let project = args.next().context(USAGE)?;
        let entry = args
            .next()
            .and_then(|s| s.into_string().ok())
            .context(USAGE)?;
        ensure!(args.next().is_none(), USAGE);
        return dev::run(binary.into(), project.into(), entry, hosts);
    }
    let source = args.next_if(|s| embedded.is_none() && !s.as_encoded_bytes().starts_with(b"--"));
    let path = source.as_deref().map(Path::new);
    let mode = args.next();
    let arg = args.next();
    ensure!(args.next().is_none(), USAGE);
    let package = match embedded {
        Some(bytes) => Package::decode(&bytes).map_err(anyhow::Error::msg)?,
        None => application(path)?,
    };
    let mode = mode
        .as_ref()
        .map(|m| m.to_str().context(USAGE))
        .transpose()?;
    let action = match (mode, arg.as_deref()) {
        (None, None) => return run(package, hosts),
        (Some("--dump"), None) => return Ok(dump(&package)),
        (Some("--diagnostics"), None) => {
            let vm = glui_vm::Vm::new(package.program)?;
            println!(
                "{}",
                serde_json::json!({
                    "source":"glui","format":4,"application":package.namespace,
                    "view":package.symbols.view,"permissions":package.permissions,
                    "resources":package.assets.keys().collect::<Vec<_>>(),
                    "functions":vm.program().functions.iter().map(|f| serde_json::json!({
                        "name":f.name,"source":f.locations.first().map(|(_, s)| s)
                    })).collect::<Vec<_>>()
                })
            );
            return Ok(());
        }
        (Some("--inspect"), None) => app::Headless::Inspect,
        (Some("--snapshot"), Some(path)) => app::Headless::Snapshot(Path::new(path)),
        (Some("--bench"), None) => app::Headless::Bench,
        (Some("--smoke"), scenario) => app::Headless::Smoke(scenario.map(Path::new)),
        _ => bail!(USAGE),
    };
    app::headless(package, path, action, hosts)
}
