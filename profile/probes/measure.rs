use super::Kind;
use crate::{cell::CellRun, dashboard, steps};

pub fn run(kind: Kind, run: &mut CellRun) {
    let (sort, roi) = match kind {
        Kind::App => (dashboard::click_sort(), dashboard::scroll_roi()),
        Kind::List => (dashboard::click_list_sort(), dashboard::list_scroll_roi()),
    };
    run.step("click-sort", |r| {
        steps::measure(r, "click-sort", "click-latency", &steps::click(r, &sort)).map(drop)
    });
    if kind == Kind::App {
        run.step("key-search", |r| {
            steps::click_once(r, dashboard::SEARCH, true)?;
            let params = steps::key(r, "z", "BackSpace", dashboard::filtered_roi());
            let result = steps::measure(r, "key-search", "key-latency", &params);
            steps::park(r, dashboard::PARK)?;
            result.map(drop)
        });
    }
    let glide = dashboard::scrolls(run.cell.rows, steps::GLIDE_VELOCITY * steps::GLIDE_SECONDS);
    let step = if glide { "scroll" } else { "scroll-wheel" };
    run.step(step, |r| {
        let motion = if glide { steps::glide } else { steps::wheel };
        let (params, duration) = motion(r, dashboard::SCROLL_POINTER, roi);
        steps::measure_pacing(r, step, "scroll-glide", &params, duration)
    });
}
