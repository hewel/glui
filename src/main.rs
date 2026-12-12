mod gui;

use anyhow::{Result, bail};
use ibex_blitz::App;

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let app = App::new(include_str!("../build/app.js"));
    match (args.next().as_deref(), args.next()) {
        (None, None) => app.run(),
        (Some("--smoke"), None) => gui::smoke(app.mount()?),
        _ => bail!("usage: ./run.sh [--smoke]"),
    }
}
