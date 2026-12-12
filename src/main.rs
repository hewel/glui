use anyhow::{Context, Result, bail, ensure};
use bytecode::{HEADER, Package};

mod app;
mod bytecode;
mod machine;
mod template;

fn load(path: &str) -> Result<Package> {
    let bytes = std::fs::read(path).with_context(|| format!("opening {path}"))?;
    let payload = bytes
        .strip_prefix(HEADER)
        .context("not a GGUI v1 package")?;
    let package: Package = bitcode::deserialize(payload).context("decoding GGUI package")?;
    for node in &package.template.nodes {
        if let Some(slot) = node.click {
            ensure!(
                slot < package.program.slots.len(),
                "invalid message slot {slot}"
            );
        }
    }
    Ok(package)
}

fn dump(Package { template, program }: &Package) {
    println!(
        "GGUI v1: {} nodes, {} styles, {} text bindings",
        template.nodes.len(),
        template.styles.len(),
        template.bindings.len()
    );
    for (node, value) in template.nodes.iter().enumerate() {
        println!(
            "node {node}: {:?} parent={:?} style={} text={:?} click={:?}",
            value.kind, value.parent, value.style, value.text, value.click
        );
    }
    println!("text bindings: {:?}", template.bindings);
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
    const USAGE: &str = "usage: gleam-vm FILE.gui [--smoke | --dump]";
    let mut args = std::env::args().skip(1);
    let path = args.next().context(USAGE)?;
    let mode = args.next();
    ensure!(args.next().is_none(), USAGE);
    let package = load(&path)?;
    let smoke = match mode.as_deref() {
        None => false,
        Some("--smoke") => true,
        Some("--dump") => return Ok(dump(&package)),
        _ => bail!(USAGE),
    };
    app::run(package, smoke)
}
