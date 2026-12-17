use std::{
    io::Read,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail, ensure};
pub use app::effects::{HostCancellation, HostError, HostRegistry};
pub use glui_bytecode::Package;
use glui_bytecode::{Content, FragmentShape, SlotKind};
pub use glui_runtime_core::{
    DeliveryPolicy, DevBindings, EndpointLimits, EndpointSpec, ExecutionPolicy, HostEvent,
    HostSender, HostStream, MailboxBudget, MailboxLimits, PayloadKind, StreamLease,
};
pub use glui_runtime_core::{surface, surface::*};
pub use peniko::Blob;

mod app;
mod dev;
mod diagnostics;
mod distribution;
mod staging;
use glui_runtime_core::{resources, time};

fn dump(package: &Package) {
    let Package {
        template,
        program,
        window,
        ..
    } = package;
    let derived = program
        .slots
        .iter()
        .filter(|s| s.kind == SlotKind::Derived)
        .count();
    print!(
        "GLUI v8: {} ({}×{}), {} sites, {} styles, {} bindings",
        window.title,
        window.width,
        window.height,
        template
            .subs
            .iter()
            .map(|sub| sub.sites.len())
            .sum::<usize>(),
        template.styles.len(),
        program.slots.len() - derived
    );
    if derived > 0 {
        print!(", {derived} derived");
    }
    println!();
    // Walk the tables, not references: dump is also useful on invalid graphs.
    for (owner, sub) in template.subs.iter().enumerate() {
        println!("sub {owner}: params={}", sub.params);
        for (index, site) in sub.sites.iter().enumerate() {
            print!("site {index}: parent={:?} ", site.parent);
            match &site.content {
                Content::Fragment {
                    slot,
                    shape: FragmentShape::Node,
                } => print!("Fragment({slot})"),
                Content::Fragment {
                    slot,
                    shape: FragmentShape::Children,
                } => print!("Fragment(children, {slot})"),
                other => print!("{other:?}"),
            }
            if !site.modifiers.is_empty() {
                print!(" modifiers: {:?}", site.modifiers);
            }
            println!();
        }
    }
    for (index, slot) in program.slots.iter().enumerate() {
        print!("slot {index}: ");
        if slot.kind == SlotKind::Derived {
            print!("derived ");
        }
        print!("fn {} ", slot.function);
        match slot.reads.as_deref() {
            Some([]) if slot.inputs.is_empty() => print!("(constant)"),
            Some(fields) => print!("(fields {fields:?})"),
            None => print!("(whole model)"),
        }
        if !slot.inputs.is_empty() {
            print!(" inputs={:?}", slot.inputs);
        }
        println!(" owner={}", slot.owner);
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

const USAGE: &str = "usage: glui FILE.glui [--inspector-socket PATH --inspector-token-file PATH | --smoke [SCENARIO] | --dump | --inspect | --snapshot PNG | --bench | --diagnostics]";

/// Host-only access to the local, read-only inspector. Use a trusted private directory.
pub struct InspectorConfig {
    /// Unused Unix socket path or local Windows pipe name.
    pub endpoint: PathBuf,
    /// New private file for this session's random token. Removed on shutdown.
    pub token_file: PathBuf,
}

#[derive(Default)]
pub struct RunOptions {
    /// Host font files registered by family name in every window, including on reload.
    pub fonts: Vec<Blob<u8>>,
    pub inspector: Option<InspectorConfig>,
    /// DevTools keyboard policy, independent of hot reload.
    pub dev_bindings: DevBindings,
}

fn inspector_args(
    mut args: impl Iterator<Item = std::ffi::OsString>,
    mut options: RunOptions,
) -> Result<RunOptions> {
    let (mut socket, mut file) = (None, None);
    while let Some(flag) = args.next() {
        let dest = match flag.to_str() {
            Some("--inspector-socket") => &mut socket,
            Some("--inspector-token-file") => &mut file,
            _ => bail!(USAGE),
        };
        let path = args.next().context(USAGE)?;
        ensure!(
            dest.is_none() && !path.is_empty() && !path.as_encoded_bytes().starts_with(b"--"),
            USAGE
        );
        *dest = Some(PathBuf::from(path));
    }
    match (socket, file) {
        (None, None) => {}
        (Some(endpoint), Some(token_file)) => {
            options.inspector = Some(InspectorConfig {
                endpoint,
                token_file,
            });
        }
        _ => bail!(USAGE),
    }
    Ok(options)
}

/// Run a decoded package on the desktop main thread. Secondary windows share
/// the same operations, subject to the package's explicit permissions.
pub fn run(package: Package, hosts: HostRegistry) -> Result<()> {
    run_with_options(package, hosts, RunOptions::default())
}

/// Run a desktop application with explicit host options.
pub fn run_with_options(package: Package, hosts: HostRegistry, options: RunOptions) -> Result<()> {
    app::run(package, None, hosts, options)
}

/// Run a `.glui` file headlessly with a smoke scenario. Use `await_idle` in
/// the scenario to wait for asynchronous callbacks before asserting results.
pub fn smoke(path: &Path, scenario: &Path, hosts: HostRegistry) -> Result<()> {
    app::headless(
        load(path)?,
        Some(path),
        app::Headless::Smoke(Some(scenario)),
        hosts,
        Vec::new(),
    )
}

/// Run the standard runtime CLI with these operations, including on dev reload.
pub fn cli(hosts: HostRegistry) -> Result<()> {
    cli_with_options(hosts, RunOptions::default())
}

/// Run the standard CLI with host options. Explicit inspector flags override the host paths.
pub fn cli_with_options(hosts: HostRegistry, options: RunOptions) -> Result<()> {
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
        return dev::run(
            binary.into(),
            project.into(),
            entry,
            hosts,
            inspector_args(args, options)?,
        );
    }
    let source = args.next_if(|s| embedded.is_none() && !s.as_encoded_bytes().starts_with(b"--"));
    let path = source.as_deref().map(Path::new);
    if args
        .peek()
        .is_some_and(|s| s.as_encoded_bytes().starts_with(b"--inspector"))
    {
        let options = inspector_args(args, options)?;
        let package = match embedded {
            Some(bytes) => Package::decode(&bytes).map_err(anyhow::Error::msg)?,
            None => application(path)?,
        };
        return run_with_options(package, hosts, options);
    }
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
        (None, None) => return run_with_options(package, hosts, options),
        (Some("--dump"), None) => return Ok(dump(&package)),
        (Some("--diagnostics"), None) => {
            let vm = glui_vm::Vm::new(package.program)?;
            vm.verify_template(&package.template)?;
            println!(
                "{}",
                serde_json::json!({
                    "schema_version":1,"source":"glui","format":6,"application":package.namespace,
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
    app::headless(package, path, action, hosts, options.fonts)
}
