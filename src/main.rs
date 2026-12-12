use std::path::Path;

use anyhow::{Context, Result, bail, ensure};
use ui_bytecode::Package;

mod app;
mod dev;

fn dump(package: &Package) {
    let Package {
        template,
        program,
        window,
        ..
    } = package;
    println!(
        "GGUI v3: {} ({}×{}), {} sites, {} styles, {} bindings",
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

fn load(path: &Path) -> Result<Package> {
    let bytes = std::fs::read(path).with_context(|| format!("opening {}", path.display()))?;
    Package::decode(&bytes).map_err(anyhow::Error::msg)
}

fn main() -> Result<()> {
    const USAGE: &str = "usage: gleam-vm FILE.gui [--smoke [SCENARIO] | --dump]";
    let mut args = std::env::args().skip(1);
    let Some(path) = args.next() else {
        let sibling = std::env::current_exe()?.with_extension("gui");
        ensure!(sibling.is_file(), USAGE);
        return app::run(load(&sibling)?, None);
    };
    if path == "--dev" {
        let binary = args.next().context(USAGE)?;
        let project = args.next().context(USAGE)?;
        let entry = args.next().context(USAGE)?;
        ensure!(args.next().is_none(), USAGE);
        return dev::run(binary.into(), project.into(), entry);
    }
    let path = Path::new(&path);
    let mode = args.next();
    let scenario = args.next();
    ensure!(
        args.next().is_none() && (scenario.is_none() || mode.as_deref() == Some("--smoke")),
        USAGE
    );
    let package = load(path)?;
    match mode.as_deref() {
        None => app::run(package, None),
        Some("--smoke") => app::smoke(package, path, scenario.as_deref().map(Path::new)),
        Some("--dump") => Ok(dump(&package)),
        _ => bail!(USAGE),
    }
}
