//! Compile against gui-bench's runner modules and lockfile without modifying that checkout.
#![allow(dead_code)]
mod cell;
mod dashboard;
mod frameworks;
mod limits;
mod phases;
mod scenarios;
mod steps;

use anyhow::{Result, ensure};
use frameworks::Framework;
use scenarios::{Cell, Effort, Kind, MAIN_HZ, Part};
use std::path::Path;

fn main() -> Result<()> {
    limits::raise_open_files();
    let fw = Framework::by_name("effect-blitz").unwrap();
    let effort = Effort {
        hover_repeats: 1,
        op_repeats: 2,
        iterations: 1,
        launches: 1,
        retries: 0,
    };
    let mut failed = false;
    for (kind, rows, reverse) in [
        (Kind::App, 30, false),
        (Kind::App, 300, true),
        (Kind::List, 10_000, false),
    ] {
        let mut codecs = ["json", "direct", "numeric", "frame"];
        if reverse {
            codecs.reverse();
        }
        for codec in codecs {
            let binary = Path::new("build/probes")
                .join(codec)
                .join(fw.binary())
                .canonicalize()?;
            let cell = Cell::new(kind, codec, rows, MAIN_HZ, Part::Full);
            eprintln!("{}", cell.dir());
            let result = cell::run(fw, &binary, cell, effort, false, Path::new("build/native"));
            if !result.errors.is_empty() || result.over_budget {
                eprintln!("probe failure: {:?}", result.errors);
                failed = true;
            }
        }
    }
    ensure!(
        !failed,
        "failed or unresponsive probe; inspect build/native"
    );
    Ok(())
}
