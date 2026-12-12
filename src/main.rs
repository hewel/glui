mod gui;
mod runtime;

use anyhow::{Context, Result, bail};
use runtime::Runtime;

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let smoke = match (args.next().as_deref(), args.next()) {
        (None, None) => false,
        (Some("--smoke"), None) => true,
        _ => bail!("usage: ./run.sh [--smoke]"),
    };
    let source = include_str!("../build/app.js");
    let runtime = Runtime::new(source).context("starting Effect UI in Ibex")?;
    gui::run(runtime, smoke)
}
