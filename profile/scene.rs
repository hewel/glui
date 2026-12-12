use crate::{App, Program};

#[path = "../../../gui-bench/apps/shared/cli.rs"]
#[rustfmt::skip]
pub(crate) mod cli;
#[path = "../../../gui-bench/apps/shared/dashboard.rs"]
#[rustfmt::skip]
pub(crate) mod dashboard;
#[path = "../../../gui-bench/apps/tauri/src/payload.rs"]
#[rustfmt::skip]
mod payload;

pub(crate) const SIZE: (u32, u32) = (1280, 800);
const CSS: &str = concat!(
    include_str!("../../../gui-bench/apps/tauri/ui/src/dashboard/dashboard.css"),
    include_str!("../../../gui-bench/apps/effect-blitz/src/dashboard.css"),
);

pub(crate) use payload::payload as data;

pub(crate) fn app(program: &Program) -> App<'_> {
    let mut app = program.app();
    app.size = SIZE;
    // The runner's hit targets and layout probes are in client coordinates.
    app.decorations = false;
    app.css = CSS;
    app.fuel = 2_000_000_000;
    app
}
