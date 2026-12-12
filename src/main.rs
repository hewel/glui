mod gui;
mod pointer;

use anyhow::{Result, bail};
use ibex_blitz::App;

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let app = App::from_bytecode(include_bytes!(concat!(env!("OUT_DIR"), "/app.ibc")));
    match (args.next().as_deref(), args.next()) {
        (None, None) => app.run(),
        (Some("--smoke"), None) => gui::smoke(app.mount()?),
        _ => bail!(
            "usage: ./run.sh [--frontend effect|solid|lui|react | --gallery effect|solid|lui|react | --entry FILE] [--smoke]"
        ),
    }
}
