use anyhow::{Result, bail};
use ibex_blitz::App;

#[path = "../../src/pointer.rs"]
mod pointer;
mod smoke;

fn main() -> Result<()> {
    let mut app = App::from_bytecode(include_bytes!(concat!(env!("OUT_DIR"), "/app.ibc")));
    app.title = "Ibex Gallery";
    app.size = (1040, 652);
    app.css = include_str!("../../build/gallery.lusx.css");
    let mut args = std::env::args().skip(1);
    match (args.next().as_deref(), args.next()) {
        (None, None) => app.run(),
        (Some("--smoke"), None) => smoke::run(app),
        _ => bail!("usage: ./run.sh --gallery effect|solid|lui|react [--smoke]"),
    }
}
