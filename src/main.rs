use std::path::Path;

use anyhow::{Context, Result, bail, ensure};
use ui_bytecode::Package;

mod app;

fn dump(package: &Package) {
    let Package {
        template,
        program,
        window,
    } = package;
    println!(
        "GGUI v2: {} ({}×{}), {} sites, {} styles, {} bindings",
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
        for (pc, op) in fun.code.iter().enumerate() {
            println!("  {pc:04} {op:?}");
        }
    }
}

fn main() -> Result<()> {
    const USAGE: &str = "usage: gleam-vm FILE.gui [--smoke [SCENARIO] | --dump]";
    let mut args = std::env::args().skip(1);
    let path = args.next().context(USAGE)?;
    let mode = args.next();
    let scenario = args.next();
    ensure!(
        args.next().is_none() && (scenario.is_none() || mode.as_deref() == Some("--smoke")),
        USAGE
    );
    let bytes = std::fs::read(&path).with_context(|| format!("opening {path}"))?;
    let package = Package::decode(&bytes).map_err(anyhow::Error::msg)?;
    drop(bytes);
    match mode.as_deref() {
        None => app::run(package),
        Some("--smoke") => app::smoke(package, scenario.as_deref().map(Path::new)),
        Some("--dump") => Ok(dump(&package)),
        _ => bail!(USAGE),
    }
}
