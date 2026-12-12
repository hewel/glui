use crate::App;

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

pub(crate) fn script(scenario: cli::Scenario) -> String {
    let data = payload::payload(scenario);
    format!(
        "const benchSpec={data};\n{}",
        include_str!("../build/dashboard.js")
    )
}

pub(crate) fn app(script: &str) -> App<'_> {
    let mut app = App::new(script);
    app.size = SIZE;
    app.css = CSS;
    app.fuel = 2_000_000_000;
    app
}
