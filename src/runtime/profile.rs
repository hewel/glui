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
    Mount,
    cli::Scenario,
    protocol::Name,
    scene::{self, SIZE},
};
use candidates::*;

#[global_allocator]
static ALLOCATOR: &StatsAlloc<System> = &INSTRUMENTED_SYSTEM;

const SAMPLES: usize = 100;
const GROUPS: usize = 5;

struct Trial {
    mount: Mount,
    runtime: Runtime,
    css_bytes: usize,
    bundle: Bundle,
    renderer: Option<VelloCpuImageRenderer>,
    pixels: Vec<u8>,
    cold_ns: u64,
}

impl Trial {
    fn new(
        bundle: Bundle,
        payload: Option<&serde_json::Value>,
        json: bool,
        gui: bool,
        micro: bool,
    ) -> Result<Self> {
        let start = Instant::now();
        let program = Program::prepare(bundle, payload, json, true, micro)?;
        let mut app = if gui {
            scene::app(&program)
        } else {
            program.app()
        };
        if !micro {
            app.size = SIZE;
        }
        let mut mount = app.initialize()?;
        // This test owns dispatch (including disposal); never re-enter the instrumented
        // dispatcher from Mount::drop, even if a comparison fails halfway through.
        let runtime = mount.runtime.take().unwrap();
        let renderer = (!micro).then(|| VelloCpuImageRenderer::new(SIZE.0, SIZE.1));
        Ok(Self {
            mount,
            runtime,
            bundle,
            css_bytes: app.css.len(),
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
        let transport = &mut self.mount.transport;
        let codec = transport.codec;
        let json = codec == Codec::Json;
        let mut wire = 0;
        let mut raw = None;
        let mut phases = None;
        let (mut words, mut capacity, mut hits, mut misses) = (0, 0, 0, 0);
        let frame;
        let (prepared, call, js, encode, ops, vm) = if let Some(frames) = &mut transport.frames {
            let prior = (frames.pool.recycle_count(), frames.pool.allocation_count());
            frame = frames.call(runtime, request, true)?;
            words = frame.frame.used_elems();
            capacity = frames.capacity;
            hits = frames.pool.recycle_count() - prior.0;
            misses = frames.pool.allocation_count() - prior.1;
            let [prepared, call, js, encode] = frame.timings;
            (prepared, call, js, encode, frame.decode()?, frame.vm())
        } else {
            let args = if json {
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
            let result = runtime.call(if json { &args[..1] } else { &args })?;
            let call = elapsed() - prepared;
            let result = ArrayView::new(&runtime.vm, result).context("missing timing envelope")?;
            let ns = |field| (result.get(field).unwrap().as_f64().unwrap() * 1e6).round() as u64;
            let (js, encode) = (ns(1), ns(2));
            if result.len() == 4 {
                phases = result.get(3);
            }
            let batch = result.get(0).unwrap();
            let ops = if json {
                let encoded = as_str_cow(&runtime.vm, batch).context("expected JSON batch")?;
                wire = encoded.len();
                let values = protocol::json::parse(&encoded)?;
                raw = Some(elapsed().saturating_sub(js));
                protocol::json::from_values(values)?
            } else {
                transport.decode(&runtime.vm, batch)?
            };
            (prepared, call, js, encode, ops, &runtime.vm)
        };
        let decoded = elapsed();
        let nodes = &mut self.mount.nodes;
        let dom = &mut self.mount.document;
        let remaining = if ops.is_empty() {
            nodes.len()
        } else {
            nodes.preflight(dom, &ops)?
        };
        if matches!(request, Request::Dispose) {
            ensure!(remaining == 1, "preflight: incomplete disposal");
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
        let stats = vm.heap_stats();
        let (bytes, owned, classes, variables) = string_bytes(&ops, codec);
        let vocabulary = if matches!(codec, Codec::Numeric | Codec::Frame) {
            use protocol::schema::{ATTRIBUTES, TAGS};
            std::mem::size_of_val(&*TAGS)
                + std::mem::size_of_val(&*ATTRIBUTES)
                + TAGS
                    .iter()
                    .chain(ATTRIBUTES.iter())
                    .map(|s| s.len())
                    .sum::<usize>()
        } else {
            0
        };
        let manifest = std::mem::size_of_val(transport.classes)
            + transport.classes.iter().map(|s| s.len()).sum::<usize>();
        let created = ops
            .iter()
            .filter(|op| matches!(op, Op::Element(..) | Op::Text(..)))
            .count();
        let removed = initial_nodes + created - nodes.len();
        let mut sample = json!({
            "codec": format!("{codec:?}").to_lowercase(),
            "bundle": self.bundle.name,
            "app_js_B": self.bundle.source_bytes, "app_ibc_B": self.bundle.code.len(),
            "vocab_B": vocabulary, "manifest_B": manifest, "css_B": self.css_bytes,
            "script_B": self.bundle.source_bytes + include_str!("../../profile/timed.js").len(),
            "class_B": classes, "variables": variables, "words": words, "capacity_B": capacity * 4,
            "hits": hits, "misses": misses,
            "ops": ops.len(), "nodes": nodes.len(), "created": created, "removed": removed,
            "strings": bytes, "owned": owned, "wire": wire,
            "allocs": allocations.allocations + allocations.reallocations,
            "allocated": allocations.bytes_allocated,
            "minor": stats.minor_gc_count - gc.minor_gc_count,
            "major": stats.major_gc_count - gc.major_gc_count,
            "heap": vm.heap.charged_bytes(),
            "cold": if matches!(request, Request::Mount) { self.cold_ns } else { 0 },
            "request": prepared, "call": call, "js": js, "encode": encode,
            "decode": decoded - prepared - call, "preflight": checked - decoded,
            "raw": raw, "bridge": checked.saturating_sub(js), "replay": replayed - checked,
            "layout": layout, "paint": paint, "total": replayed + layout + paint
        });
        if let Some(details) = phases {
            let details = as_str_cow(vm, details).context("expected dashboard phase timings")?;
            sample["phases"] = serde_json::from_str(&details)?;
        }
        Ok(sample)
    }
}

// Count logical UTF-8 bytes, including repeated op names, separately from JSON wire
// bytes and from payloads whose decoding required an owned Rust string.
fn string_bytes(ops: &[Op<'_>], codec: Codec) -> (usize, usize, usize, usize) {
    let (mut bytes, mut owned, mut classes, mut variables) = (0, 0, 0, 0);
    let mut field = |s: &Cow<'_, str>| {
        if matches!(s, Cow::Owned(_)) {
            owned += s.len();
        }
        s.len()
    };
    let opcode = |len| {
        if matches!(codec, Codec::Numeric | Codec::Frame) {
            0
        } else {
            len
        }
    };
    for op in ops {
        bytes += match op {
            Op::Element(_, name) => {
                opcode(2)
                    + match name {
                        Name::Dynamic(s) => field(s),
                        Name::Known(_) => 0,
                    }
            }
            Op::Text(_, text) => opcode(4) + field(text),
            Op::SetText(_, text) => opcode(7) + field(text),
            Op::Attr(_, Name::Known(_), _) if codec == Codec::Compact => 7, // styleId
            Op::Attr(_, name, value) | Op::Prop(_, name, value) => {
                let size = value.as_ref().map_or(0, &mut field);
                if &**name == "class" {
                    classes += size;
                }
                opcode(4)
                    + size
                    + match name {
                        Name::Dynamic(s) => field(s),
                        Name::Known(_) => 0,
                    }
            }
            Op::Variable(_, name, value) => {
                variables += 1;
                3 + field(name) + value.as_ref().map_or(0, &mut field)
            }
            Op::Insert(..) | Op::Remove(..) | Op::Listen(..) | Op::Decide(..) => opcode(6),
            Op::Focus(..) => opcode(5),
            Op::ScrollTo(..) => opcode(8),
            Op::ScrollIntoView(..) => opcode(14),
        };
    }
    (bytes, owned, classes, variables)
}

#[derive(Clone, Copy, PartialEq)]
enum Experiment {
    Micro,
    Disclosure,
    Codecs,
    Phases,
    Frontends,
}

impl Experiment {
    fn index(self, i: usize, round: usize, n: usize) -> usize {
        if self == Self::Frontends {
            (i + round) % n
        } else if round.is_multiple_of(2) {
            i
        } else {
            n - 1 - i
        }
    }
}

struct Pair<'a> {
    name: String,
    experiment: Experiment,
    run: usize,
    trials: Vec<Trial>,
    output: &'a mut BufWriter<File>,
}

impl<'a> Pair<'a> {
    fn new(
        name: String,
        payload: Option<&serde_json::Value>,
        variants: &[(Bundle, bool)],
        experiment: Experiment,
        run: usize,
        output: &'a mut BufWriter<File>,
    ) -> Result<Self> {
        let mut trials = Vec::with_capacity(variants.len());
        for i in 0..variants.len() {
            let idx = experiment.index(i, run, variants.len());
            let (bundle, json) = variants[idx];
            trials.push(
                Trial::new(
                    bundle,
                    payload,
                    json,
                    !matches!(experiment, Experiment::Micro | Experiment::Disclosure),
                    experiment == Experiment::Micro,
                )
                .with_context(|| format!("{name} loading {}", bundle.name))?,
            );
        }
        if experiment == Experiment::Frontends {
            trials.rotate_right(run % variants.len());
        } else if !run.is_multiple_of(2) {
            trials.reverse();
        }
        let mut pair = Self {
            name,
            experiment,
            run,
            trials,
            output,
        };
        pair.step("mount", Request::Mount, 0)?;
        Ok(pair)
    }

    fn step(&mut self, action: &str, request: Request<'_>, group: usize) -> Result<()> {
        self.step_with(action, group, |_| request)
    }

    fn event(&mut self, action: &str, targets: &[Id], event: &Event, group: usize) -> Result<()> {
        self.step_with(action, group, |index| Request::Event(targets[index], event))
    }

    fn step_with<'event>(
        &mut self,
        action: &str,
        group: usize,
        make_request: impl Fn(usize) -> Request<'event>,
    ) -> Result<()> {
        for i in 0..self.trials.len() {
            let index = self
                .experiment
                .index(i, group + self.run, self.trials.len());
            let trial = &mut self.trials[index];
            let request = make_request(index);
            let mut sample = trial
                .measure(request)
                .with_context(|| format!("{} {action} {}", self.name, trial.bundle.name))?;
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
        let a = &self.trials[0];
        for b in &self.trials[1..] {
            comparison::compare_tree(&a.mount, &b.mount, self.experiment != Experiment::Frontends);
            assert!(
                a.pixels == b.pixels,
                "{}: {} RGBA frame diverged",
                self.name,
                b.bundle.name
            );
        }
    }

    fn targets(&self, selector: &str) -> Vec<Id> {
        self.trials
            .iter()
            .map(|trial| {
                let mount = &trial.mount;
                let node = mount
                    .document
                    .query_selector(selector)
                    .unwrap()
                    .unwrap_or_else(|| panic!("{} missing {selector}", trial.bundle.name));
                mount.nodes.logical(node).unwrap()
            })
            .collect()
    }

    fn row_ids(&self) -> Vec<Vec<(String, Id)>> {
        self.trials
            .iter()
            .map(|trial| {
                let mount = &trial.mount;
                let mut rows: Vec<_> = mount
                    .document
                    .query_selector_all(".order")
                    .unwrap()
                    .into_iter()
                    .map(|node| {
                        (
                            mount.document.get_node(node).unwrap().text_content(),
                            mount.nodes.logical(node).unwrap(),
                        )
                    })
                    .collect();
                rows.sort_unstable();
                rows
            })
            .collect()
    }

    fn finish(mut self) -> Result<()> {
        self.step("dispose", Request::Dispose, 0)
    }
}

#[test]
fn timed_modules_preserve_payload_and_updates_across_collections() -> Result<()> {
    let data = json!({ "workload": "mixed", "count": 3 });
    for (bundle, json) in [
        (WORKLOAD, true),
        (WORKLOAD, false),
        (WORKLOAD_NUMERIC, false),
        (WORKLOAD_FRAME, false),
    ] {
        let mut trial = Trial::new(bundle, Some(&data), json, false, true)?;
        trial.measure(Request::Mount)?;
        trial.runtime.vm.collect_major()?;
        trial.measure(Request::Event(1, &Event::Click))?;
        let last = trial.mount.nodes.native(4).unwrap();
        assert_eq!(
            trial.mount.document.get_node(last).unwrap().text_content(),
            "一 2\u{1F680}"
        );
        trial.measure(Request::Dispose)?;
    }
    Ok(())
}

fn micro(output: &mut BufWriter<File>, workload: &str, count: usize) -> Result<()> {
    let mut pair = Pair::new(
        format!("{workload}-{count}"),
        Some(&json!({ "workload": workload, "count": count })),
        &[
            (WORKLOAD, true),
            (WORKLOAD, false),
            (WORKLOAD_NUMERIC, false),
            (WORKLOAD_FRAME, false),
        ],
        Experiment::Micro,
        0,
        output,
    )?;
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

#[test]
#[ignore = "run with ./profile.sh phases on an otherwise idle host"]
fn dashboard_phases() -> Result<()> {
    let mut output = BufWriter::new(File::create("build/phases.jsonl")?);
    for scenario in [
        Scenario::App { count: 300 },
        Scenario::List { count: 10_000 },
    ] {
        for run in 0..6 {
            dashboard(&mut output, scenario, run, Experiment::Phases)?;
        }
    }
    output.flush()?;
    Ok(())
}

#[cfg(feature = "frontends")]
#[test]
#[ignore = "run with ./profile.sh frontends on an otherwise idle host"]
fn dashboard_frontends() -> Result<()> {
    let mut output = BufWriter::new(File::create("build/frontends.jsonl")?);
    for scenario in [
        Scenario::App { count: 300 },
        Scenario::List { count: 10_000 },
    ] {
        for run in 0..8 {
            dashboard(&mut output, scenario, run, Experiment::Frontends)?;
        }
    }
    output.flush()?;
    Ok(())
}

fn dashboard(
    output: &mut BufWriter<File>,
    scenario: Scenario,
    run: usize,
    experiment: Experiment,
) -> Result<()> {
    let name = match scenario {
        Scenario::App { count } => format!("app-{count}"),
        Scenario::List { count } => format!("list-{count}"),
    };
    let variants: &[_] = match experiment {
        #[cfg(feature = "frontends")]
        Experiment::Frontends => &[
            (DASHBOARD, false),
            (DASHBOARD_LUI, false),
            (DASHBOARD_SOLID, false),
            (DASHBOARD_REACT, false),
        ],
        Experiment::Phases => &[
            (DASHBOARD_PLAIN, false),
            (DASHBOARD, false),
            (DASHBOARD_PHASES, false),
            (DASHBOARD_HOST, false),
        ],
        Experiment::Codecs => &[
            (DASHBOARD, true),
            (DASHBOARD, false),
            (DASHBOARD_NUMERIC, false),
            (DASHBOARD_FRAME, false),
        ],
        _ => unreachable!(),
    };
    let mut pair = Pair::new(
        name,
        Some(&scene::data(scenario)),
        variants,
        experiment,
        run,
        output,
    )?;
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
    let sort = pair.targets(".sort");
    let frontends = experiment == Experiment::Frontends;
    let identities =
        (frontends && matches!(scenario, Scenario::App { .. })).then(|| pair.row_ids());
    pair.event("sort", &sort, &Event::Click, 1)?;
    assert_eq!(pair.targets(".sort.sorted"), sort);
    if let Some(before) = identities {
        assert_eq!(pair.row_ids(), before, "sorting replaced a keyed order");
    }
    if let Scenario::App { count } = scenario {
        let input = pair.targets(".search");
        pair.event("input", &input, &Event::Input("z".into()), 0)?;
        assert!(
            pair.trials[0]
                .mount
                .document
                .query_selector(".order")
                .unwrap()
                .is_none()
        );
        pair.event("clear", &input, &Event::Input(String::new()), 1)?;
        assert_eq!(pair.targets(".search"), input);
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
    let selector = if list { ".list__rows" } else { ".content" };
    let scroller = pair.targets(selector);
    let scroll = |pair: &mut Pair<'_>, delta, action, group| {
        let mut viewport = None;
        for (trial, &target) in pair.trials.iter_mut().zip(&scroller) {
            let id = trial.mount.nodes.native(target).unwrap();
            let dom = &mut trial.mount.document;
            dom.scroll_node_by(id, 0., delta);
            let data = dom.get_node(id).unwrap().scroll_event_data();
            assert!(data.scroll_top > 0.);
            let reference = viewport.get_or_insert(data.clone());
            assert_eq!(reference.scroll_top, data.scroll_top);
            assert_eq!(reference.client_height, data.client_height);
        }
        pair.event(action, &scroller, &Event::Scroll(viewport.unwrap()), group)?;
        assert_eq!(pair.targets(selector), scroller);
        Ok::<_, anyhow::Error>(())
    };
    scroll(&mut pair, if list { -5200. } else { -520. }, "scroll", 0)?;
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
        if experiment != Experiment::Codecs {
            // A second, overlapping viewport exercises reuse, unlike the large jump.
            let row = scene::dashboard::ORDER_ROW_HEIGHT;
            let before = frontends.then(|| pair.row_ids());
            scroll(&mut pair, -f64::from(row), "scroll-row", 1)?;
            if let Some(before) = before {
                for (old, new) in before.iter().zip(pair.row_ids()) {
                    assert_eq!(old.iter().filter(|r| new.contains(r)).count(), rows - 1);
                }
            }
        }
        if frontends {
            pair.event("unsort", &sort, &Event::Click, 0)?;
        }
    } else if frontends {
        let search = pair.targets(".search");
        for (group, (action, selector)) in [
            ("menu", ".export__button"),
            ("close-menu", ".menu__item"),
            ("live", ".live .switch"),
            ("stop", ".live .switch"),
            ("series", ".segment:nth-child(2)"),
            ("compare", ".compare .switch"),
            ("filter", ".check__box"),
            ("reset", ".button--secondary"),
            ("messages", ".nav__item:nth-child(7)"),
            ("empty", ".nav__item:nth-child(2)"),
            ("overview", ".nav__item:first-child"),
        ]
        .into_iter()
        .enumerate()
        {
            let targets = pair.targets(selector);
            // Prepending the previous period must not repurpose the current bar.
            let bar = (action == "compare").then(|| pair.targets(".slot > .bar:last-child"));
            pair.event(action, &targets, &Event::Click, group)?;
            if let Some(current) = bar {
                assert_eq!(pair.targets(".slot > .bar:last-child"), current);
            }
        }
        assert_eq!(pair.targets(".search"), search);
    }
    pair.finish()
}

fn disclosure(output: &mut BufWriter<File>, run: usize) -> Result<()> {
    let mut pair = Pair::new(
        "disclosure".into(),
        None,
        &[(DISCLOSURE, false), (DISCLOSURE_COMPACT, false)],
        Experiment::Disclosure,
        run,
        output,
    )?;
    for (group, action) in [
        "trigger", "theme", "padding", "grow", "width", "class", "unset", "width", "trigger",
    ]
    .iter()
    .enumerate()
    {
        let targets = pair.targets(&format!("#style-{action}"));
        let action = match group {
            7 => "restore",
            8 => "close",
            _ => action,
        };
        pair.event(action, &targets, &Event::Click, group)?;
        if run == 0 && matches!(action, "trigger" | "unset") {
            fs::write(
                format!("build/disclosure-{action}.rgba"),
                &pair.trials[0].pixels,
            )?;
        }
    }
    pair.finish()
}

// Isolate style traversal on separate mounts: the normal frame timings above always
// use Blitz's unmodified resolve + paint path, which already includes this work.
fn variable_updates() -> Result<()> {
    let mut output = BufWriter::new(File::create("build/variables.csv")?);
    writeln!(output, "codec,group,update_ns,style_ns")?;
    let mut mounts = Vec::new();
    for compact in [false, true] {
        let program = Program::disclosure(compact)?;
        let mut app = program.app();
        app.size = SIZE;
        let mut mount = app.mount()?;
        let target = |name| {
            mount
                .target(mount.document.get_element_by_id(name).unwrap())
                .unwrap()
        };
        let (open, grow) = (target("style-trigger"), target("style-grow"));
        mount.send(open, Event::Click)?;
        mount.document.resolve_at_time_origin();
        mounts.push((mount, grow));
    }
    for group in 0..=GROUPS {
        for _ in 0..if group == 0 { 10 } else { SAMPLES } {
            for i in 0..2 {
                let index = if group.is_multiple_of(2) { i } else { 1 - i };
                let (mount, grow) = &mut mounts[index];
                let start = Instant::now();
                let count = mount.send(*grow, Event::Click)?;
                let updated = start.elapsed();
                // Same animation time as resolve_at_time_origin, no running animations.
                mount.document.resolve_stylist(0.);
                let style = start.elapsed() - updated;
                assert_eq!(count, 1);
                mount.document.resolve_at_time_origin();
                if group > 0 {
                    writeln!(
                        output,
                        "{:?},{group},{},{}",
                        mount.transport.codec,
                        updated.as_nanos(),
                        style.as_nanos()
                    )?;
                }
            }
        }
        comparison::same_tree(&mounts[0].0, &mounts[1].0);
    }
    output.flush()?;
    Ok(())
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
            dashboard(&mut output, scenario, run, Experiment::Codecs)?;
        }
    }
    for run in 0..4 {
        disclosure(&mut output, run)?;
    }
    micro(&mut output, "empty", 0)?;
    micro(&mut output, "text", 1)?;
    for count in [100, 1000] {
        for workload in ["text", "mixed", "attr", "move"] {
            micro(&mut output, workload, count)?;
        }
    }
    output.flush()?;
    variable_updates()
}
