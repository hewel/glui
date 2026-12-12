use anyhow::{Result, bail};
use ibex_blitz::Program;

fn main() -> Result<()> {
    let compact = match std::env::args().skip(1).collect::<Vec<_>>().as_slice() {
        [] => false,
        [flag] if flag == "--compact" => true,
        _ => bail!("usage: disclosure [--compact]"),
    };
    let program = Program::disclosure(compact)?;
    let mut app = program.app();
    app.size = (960, 800);
    app.title = "Effect UI · Disclosure";
    app.run()
}
