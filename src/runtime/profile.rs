//! Opt-in, single-threaded comparison. No profiling hooks run in the shipped host.
use std::alloc::System;
use std::borrow::Cow;
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::time::Instant;

use anyrender::ImageRenderer;
use anyrender_vello_cpu::VelloCpuImageRenderer;
use ibex_seam::{ArrayView, as_str_cow};
use stats_alloc::{INSTRUMENTED_SYSTEM, StatsAlloc};

use super::*;
use crate::{
    App, Mount,
    cli::Scenario,
    scene::{self, SIZE},
};

#[global_allocator]
static ALLOCATOR: &StatsAlloc<System> = &INSTRUMENTED_SYSTEM;

const SAMPLES: usize = 100;
const GROUPS: usize = 5;

struct Trial {
    mount: Mount,
    runtime: Runtime,
    json: bool,
    renderer: Option<VelloCpuImageRenderer>,
    pixels: Vec<u8>,
    cold_ns: u64,
}

impl Trial {
    fn new(script: &str, json: bool, gui: bool) -> Result<Self> {
        let script = format!(
            "const json = {json};\n{script}\n{}",
            include_str!("../../profile/timed.js")
        );
        let app = if gui {
            scene::app(&script)
        } else {
            App::new(&script)
        };
        let start = Instant::now();
        let mut mount = app.initialize()?;
        // This test owns dispatch (including disposal); never re-enter the instrumented
        // dispatcher from Mount::drop, even if a comparison fails halfway through.
        let runtime = mount.runtime.take().unwrap();
        let renderer = gui.then(|| VelloCpuImageRenderer::new(SIZE.0, SIZE.1));
        Ok(Self {
            mount,
            runtime,
            json,
            renderer,
            pixels: Vec::new(),
            cold_ns: start.elapsed().as_nanos() as u64,
        })
    }

    fn measure(&mut self, request: Request<'_>) -> Result<serde_json::Value> {
        let runtime = &mut self.runtime;
        let initial_nodes = self.mount.nodes.len();
        let gc = runtime.vm.heap_stats();
        let before = ALLOCATOR.stats();
        let start = Instant::now();
        let elapsed = || start.elapsed().as_nanos() as u64;
        let args = if self.json {
            [
                runtime.json_argument(request)?,
                Value::UNDEFINED,
                Value::UNDEFINED,
                Value::UNDEFINED,
            ]
        } else {
            runtime.arguments(request)?
        };
        let prepared = elapsed();
        let result = runtime.call(if self.json { &args[..1] } else { &args })?;
        let called = elapsed();
        let result = ArrayView::new(&runtime.vm, result).context("missing timing envelope")?;
        let ns = |field| (result.get(field).unwrap().as_f64().unwrap() * 1e6).round() as u64;
        let (js, encode) = (ns(1), ns(2));
        let batch = result.get(0).unwrap();
        let mut wire = 0;
        let mut raw = None;
        let ops = if self.json {
            let encoded = as_str_cow(&runtime.vm, batch).context("expected JSON batch")?;
            wire = encoded.len();
            let values = protocol::json::parse(&encoded)?;
            // The original JSON bridge ended at Vec<Value>, before typed validation.
            raw = Some(elapsed().saturating_sub(js));
            protocol::json::from_values(values)?
        } else {
            protocol::decode(&runtime.vm, batch)?
        };
        let decoded = elapsed();
        let nodes = &mut self.mount.nodes;
        let dom = &mut self.mount.document;
        if !ops.is_empty() {
            nodes.preflight(dom, &ops)?;
        }
        let checked = elapsed();
        let allocations = ALLOCATOR.stats() - before;
        nodes.replay(dom, &ops)?;
        let replayed = elapsed();
        let mut layout = 0;
        let mut paint = 0;
        if let Some(renderer) = &mut self.renderer {
            dom.resolve_at_time_origin();
            layout = elapsed() - replayed;
            renderer.reset();
            renderer.render_to_vec(
                |scene| {
                    blitz_paint::paint_scene(scene, dom, 1., SIZE.0, SIZE.1, 0, 0);
                },
                &mut self.pixels,
            );
            paint = elapsed() - replayed - layout;
        }
        let stats = runtime.vm.heap_stats();
        let (bytes, owned) = string_bytes(&ops);
        let created = ops
            .iter()
            .filter(|op| matches!(op, Op::Element(..) | Op::Text(..)))
            .count();
        let removed = initial_nodes + created - nodes.len();
        Ok(json!({
            "codec": if self.json { "json" } else { "direct" },
            "ops": ops.len(), "nodes": nodes.len(), "created": created, "removed": removed,
            "strings": bytes, "owned": owned, "wire": wire,
            "allocs": allocations.allocations + allocations.reallocations,
            "allocated": allocations.bytes_allocated,
            "minor": stats.minor_gc_count - gc.minor_gc_count,
            "major": stats.major_gc_count - gc.major_gc_count,
            "heap": runtime.vm.heap.charged_bytes(),
            "cold": if matches!(request, Request::Mount) { self.cold_ns } else { 0 },
            "request": prepared, "call": called - prepared, "js": js, "encode": encode,
            "decode": decoded - called, "preflight": checked - decoded,
            "raw": raw, "bridge": checked.saturating_sub(js), "replay": replayed - checked,
            "layout": layout, "paint": paint, "total": replayed + layout + paint
        }))
    }
}

// Count logical UTF-8 bytes, including repeated op names, separately from JSON wire
// bytes and from payloads whose decoding required an owned Rust string.
fn string_bytes(ops: &[Op<'_>]) -> (usize, usize) {
    let (mut bytes, mut owned) = (0, 0);
    let mut field = |s: &Cow<'_, str>| {
        if matches!(s, Cow::Owned(_)) {
            owned += s.len();
        }
        s.len()
    };
    for op in ops {
        bytes += match op {
            Op::Element(_, tag) => 2 + field(tag),
            Op::Text(_, text) => 4 + field(text),
            Op::SetText(_, text) => 7 + field(text),
            Op::Attr(_, name, value) => 4 + field(name) + value.as_ref().map_or(0, &mut field),
            Op::Insert(..) | Op::Remove(..) => 6,
        };
    }
    (bytes, owned)
}

struct Pair<'a> {
    name: String,
    run: usize,
    trials: [Trial; 2],
    output: &'a mut BufWriter<File>,
}

impl<'a> Pair<'a> {
    fn new(
        name: String,
        script: &str,
        gui: bool,
        run: usize,
        output: &'a mut BufWriter<File>,
    ) -> Result<Self> {
        let json_first = run.is_multiple_of(2);
        let first = Trial::new(script, json_first, gui)?;
        let second = Trial::new(script, !json_first, gui)?;
        let mut pair = Self {
            name,
            run,
            trials: if json_first {
                [first, second]
            } else {
                [second, first]
            },
            output,
        };
        pair.step("mount", Request::Mount, 0)?;
        Ok(pair)
    }

    fn step(&mut self, action: &str, request: Request<'_>, group: usize) -> Result<()> {
        let order = if (group + self.run).is_multiple_of(2) {
            [0, 1]
        } else {
            [1, 0]
        };
        for index in order {
            let trial = &mut self.trials[index];
            let mut sample = trial
                .measure(request)
                .with_context(|| format!("{} {action} codec {index}", self.name))?;
            sample["case"] = json!(self.name);
            sample["run"] = json!(self.run);
            sample["action"] = json!(action);
            sample["group"] = json!(group);
            if matches!(request, Request::Dispose) {
                assert_eq!(trial.mount.nodes.len(), 1);
                trial.runtime.vm.collect_major()?;
                sample["after_gc"] = json!(trial.runtime.vm.heap.charged_bytes());
            }
            writeln!(self.output, "{sample}")?;
        }
        if group == 0 || self.trials[0].renderer.is_some() {
            self.compare();
        }
        Ok(())
    }

    fn compare(&self) {
        let [a, b] = &self.trials;
        comparison::same_tree(&a.mount, &b.mount);
        assert!(a.pixels == b.pixels, "{}: RGBA frames diverged", self.name);
    }

    fn target(&self, selector: &str) -> Id {
        let mount = &self.trials[0].mount;
        let node = mount.document.query_selector(selector).unwrap().unwrap();
        mount.nodes.logical(node).unwrap()
    }

    fn finish(mut self) -> Result<()> {
        self.step("dispose", Request::Dispose, 0)
    }
}

fn micro(output: &mut BufWriter<File>, workload: &str, count: usize) -> Result<()> {
    let script = format!(
        "const workload='{workload}', count={count};\n{}",
        include_str!("../../profile/workload.js")
    );
    let mut pair = Pair::new(format!("{workload}-{count}"), &script, false, 0, output)?;
    let update = Request::Event(1, &Event::Click);
    for trial in &mut pair.trials {
        for _ in 0..10 {
            trial.measure(update)?;
        }
    }
    for group in 1..=GROUPS {
        for _ in 0..SAMPLES {
            pair.step("update", update, group)?;
        }
        pair.compare();
    }
    pair.finish()
}

fn dashboard(output: &mut BufWriter<File>, scenario: Scenario, run: usize) -> Result<()> {
    let name = match scenario {
        Scenario::App { count } => format!("app-{count}"),
        Scenario::List { count } => format!("list-{count}"),
    };
    let mut pair = Pair::new(name, &scene::script(scenario), true, run, output)?;
    let capture = |pair: &Pair<'_>, action| {
        if run != 0 {
            return Ok(());
        }
        fs::write(
            format!("build/{}-{action}.rgba", pair.name),
            &pair.trials[1].pixels,
        )
    };
    capture(&pair, "mount")?;
    let sort = pair.target(".sort");
    pair.step("sort", Request::Event(sort, &Event::Click), 1)?;
    assert_eq!(pair.target(".sort.sorted"), sort);
    if let Scenario::App { count } = scenario {
        let input = pair.target(".search");
        pair.step("input", Request::Event(input, &Event::Input("z".into())), 0)?;
        assert!(
            pair.trials[0]
                .mount
                .document
                .query_selector(".order")
                .unwrap()
                .is_none()
        );
        pair.step(
            "clear",
            Request::Event(input, &Event::Input(String::new())),
            1,
        )?;
        assert_eq!(pair.target(".search"), input);
        assert_eq!(
            pair.trials[0]
                .mount
                .document
                .query_selector_all(".order")
                .unwrap()
                .len(),
            count
        );
    }
    let list = matches!(scenario, Scenario::List { .. });
    let scroller = pair.target(if list { ".list__rows" } else { ".content" });
    let mut scroll = None;
    for trial in &mut pair.trials {
        let id = trial.mount.nodes.native(scroller).unwrap();
        let dom = &mut trial.mount.document;
        dom.scroll_node_by(id, 0., if list { -5200. } else { -520. });
        let data = dom.get_node(id).unwrap().scroll_event_data();
        assert!(data.scroll_top > 0.);
        scroll = Some(Event::Scroll {
            top: data.scroll_top,
            height: data.client_height,
        });
    }
    pair.step("scroll", Request::Event(scroller, &scroll.unwrap()), 0)?;
    capture(&pair, "scroll")?;
    if list {
        let rows = pair.trials[0]
            .mount
            .document
            .query_selector_all(".list__row")
            .unwrap()
            .len();
        assert!(
            (25..40).contains(&rows),
            "expected a window plus overscan, got {rows}"
        );
    }
    pair.finish()
}

#[test]
#[ignore = "run with ./profile.sh on an otherwise idle host"]
fn paired_turns() -> Result<()> {
    let mut output = BufWriter::new(File::create("build/turns.jsonl")?);
    for scenario in [
        Scenario::App { count: 30 },
        Scenario::App { count: 300 },
        Scenario::List { count: 10_000 },
    ] {
        for run in 0..4 {
            dashboard(&mut output, scenario, run)?;
        }
    }
    micro(&mut output, "empty", 0)?;
    micro(&mut output, "text", 1)?;
    for count in [100, 1000] {
        for workload in ["text", "mixed", "attr", "move"] {
            micro(&mut output, workload, count)?;
        }
    }
    output.flush()?;
    Ok(())
}
