use crate::app::NativeExt;
use crate::time::{Duration, Instant};
use std::path::Path;

use anyhow::{Context, Result, bail, ensure};
use anyrender::ImageRenderer;
use anyrender_vello_cpu::VelloCpuImageRenderer;

use super::{
    App, FrameProfile, Headless, Kind, NodeId, Scene, Stage, access,
    input::{Input, activate},
    profile::StageCounters,
    window::perf,
};

mod fixture;

pub(super) struct SmokeHost(pub(super) (u32, u32));
impl super::input::Host for SmokeHost {
    fn viewport(&self) -> super::input::Viewport {
        super::input::Viewport {
            size: self.0,
            scale: 1.,
        }
    }
    fn emit(&self, _: super::input::HostAction) {}
}

// Only explicit redraws and waits for visible state advance virtual time.
// Settling I/O or awaiting idle must not drive a perpetual animation.
const FRAME_STEP: Duration = Duration::from_millis(16);

fn surface_ready(status: Option<&crate::SurfaceStatus>, minimum: u64) -> Result<bool> {
    let Some(status) = status else {
        return Ok(false);
    };
    if let Some(error) = &status.failure {
        bail!("surface retired: {error:?}");
    }
    Ok(status.revision.is_some_and(|revision| revision >= minimum))
}

#[test]
fn retired_surface_cannot_satisfy_a_wait_with_its_last_revision() {
    let status = crate::SurfaceStatus {
        generation: 1,
        revision: Some(1),
        visible: true,
        size_epoch: 1,
        failure: Some(crate::HostError::NotFound),
        last_rejection: None,
    };
    for minimum in [0, 1, 2] {
        assert!(surface_ready(Some(&status), minimum).is_err());
    }
}

fn motion_pending(app: &App) -> bool {
    app.is_animating() || app.has_pending_animation()
}

fn tick(app: &mut App, input: &mut Input, delta: Duration) -> Result<()> {
    app.tick_clock(delta)?;
    app.settle_frame(|app| input.settle_headless(app))
}

fn step_frame(app: &mut App, input: &mut Input) -> Result<()> {
    if app.wants_frame() || motion_pending(app) {
        tick(app, input, FRAME_STEP)?;
    } else if app.effects.has_scrolls() {
        input.settle_headless(app)?;
    }
    Ok(())
}

fn await_motion(app: &mut App, input: &mut Input) -> Result<()> {
    let mut remaining = Duration::from_secs(10);
    while app.has_finite_motion() {
        ensure!(!remaining.is_zero(), "motion did not settle within 10s");
        let delta = FRAME_STEP.min(remaining);
        tick(app, input, delta)?;
        remaining -= delta;
    }
    Ok(())
}

fn paint(app: &mut App, renderer: &mut VelloCpuImageRenderer, pixels: &mut Vec<u8>) {
    let start = Instant::now();
    app.prepare_surfaces(Instant::now());
    let present = app.painter.profile().enter(Stage::CpuPresent);
    renderer.reset();
    renderer.render_to_vec(
        |target| {
            let _encode = app.painter.profile().enter(Stage::SceneEncode);
            app.painter
                .paint(&app.scene, target, app.size, 1.0, app.hovered, None, None);
            app.overlay(target, 1.0);
        },
        pixels,
    );
    drop(present);
    app.frame_elapsed(start.elapsed());
}

fn snapshot(app: &App, pixels: &[u8], path: &Path) -> Result<()> {
    image::save_buffer_with_format(
        path,
        pixels,
        app.size.0,
        app.size.1,
        image::ColorType::Rgba8,
        image::ImageFormat::Png,
    )?;
    Ok(())
}

pub(super) fn settled(app: &mut App, input: &mut Input, idle: bool) -> Result<()> {
    if app.effects.has_scrolls() {
        input.settle_headless(app)?;
    }
    app.painter.prepare(&app.scene, app.size, 1.0);
    wait_until(app, input, false, |app| {
        (!idle || (app.effects.is_idle() && app.tools.deferred.is_empty()))
            && !app.effects.pending_io()
            && app.painter.asset_deadline().is_none()
    })
}

fn find(scene: &Scene, label: &str) -> Result<usize> {
    scene
        .nodes
        .iter()
        .position(|n| n.text == label && !access::is_private(scene, n.id))
        .with_context(|| format!("missing label: {label}"))
}

fn hit(app: &mut App, id: NodeId) -> Result<()> {
    ensure!(
        !app.scene.blocked(id),
        "control is disabled or outside the active modal"
    );
    app.painter.reveal(id);
    let (x, y) = app.painter.center(id);
    ensure!(app.painter.hit(x, y) == Some(id), "control is not hittable");
    Ok(())
}

fn named(app: &App, name: &str) -> Result<NodeId> {
    app.scene
        .nodes
        .iter()
        .find(|n| n.attrs.id == name)
        .map(|n| n.id)
        .with_context(|| format!("missing control #{name}"))
}

pub(super) fn semantic(app: &App, input: &Input, action: &str, arg: &str) -> Result<()> {
    let (target, expected) = arg
        .split_once(" | ")
        .context("expected target | assertion")?;
    match action {
        "selection" => {
            let (anchor, caret) = expected
                .split_once("..")
                .context("expected anchor..caret")?;
            let actual = input
                .selection(app, named(app, target)?)
                .context("no public editor")?;
            ensure!(
                actual == (anchor.parse()?, caret.parse()?),
                "#{target}: selection is {}..{}, expected {expected}",
                actual.0,
                actual.1
            );
        }
        "scroll_pos" => {
            let (x, y) = expected.split_once(',').context("expected x,y")?;
            let (actual, _) = app
                .painter
                .access_scroll(named(app, target)?)
                .context("not scrollable")?;
            ensure!(
                (actual.x, actual.y) == (x.parse()?, y.parse()?),
                "#{target}: scroll is {},{}, expected {expected}",
                actual.x,
                actual.y
            );
        }
        _ => {
            let tree = access::snapshot(app);
            let mut fields = expected.split(" | ");
            let name = fields.next().unwrap();
            let mut disabled = None;
            let mut expanded = None;
            let mut selected = None;
            let mut focused = None;
            let mut live = None;
            let mut atomic = None;
            let mut value = None;
            for field in fields {
                let (key, data) = field.split_once('=').context("expected property=value")?;
                match key {
                    "disabled" => disabled = Some(data.parse::<bool>()?),
                    "expanded" => expanded = Some(data.parse::<bool>()?),
                    "selected" => selected = Some(data.parse::<bool>()?),
                    "focused" => focused = Some(data.parse::<bool>()?),
                    "live" => live = Some(access::live(super::events::live_mode(data)?)),
                    "atomic" => atomic = Some(data.parse::<bool>()?),
                    "value" => value = Some(data.replace("\\n", "\n")),
                    _ => bail!("unknown accessibility property {key}"),
                }
            }
            let found = access::query(&tree, |node, has_focus| {
                (name == "*" || node.label().unwrap_or_default() == name)
                    && (action != "a11y_focused" || has_focus)
                    && focused.is_none_or(|v| has_focus == v)
                    && live.is_none_or(|v| node.live().unwrap_or(accesskit::Live::Off) == v)
                    && atomic.is_none_or(|v| node.is_live_atomic() == v)
                    && disabled.is_none_or(|v| node.is_disabled() == v)
                    && expanded.is_none_or(|v| node.is_expanded() == Some(v))
                    && selected.is_none_or(|v| node.is_selected() == Some(v))
                    && value.as_deref().is_none_or(|v| node.value() == Some(v))
                    && (target == "*" || format!("{:?}", node.role()) == target)
            })
            .next();
            ensure!(
                found.is_some(),
                "no matching accessible node: {action} {arg}"
            );
        }
    }
    Ok(())
}

fn wait_until(
    app: &mut App,
    input: &mut Input,
    drive_frames: bool,
    ready: impl Fn(&App) -> bool,
) -> Result<()> {
    let limit = Instant::now() + Duration::from_secs(5);
    let mut next_frame = Instant::now() + FRAME_STEP;
    while !ready(app) {
        for _ in 0..64 {
            let Some((command, data)) = app.effects.take_window() else {
                break;
            };
            if command == "title" {
                app.title = data;
            } else {
                app.platform(
                    "window_error",
                    &format!("{command} requires a desktop window"),
                )?;
            }
        }
        if app.tick(input)? {
            app.painter.prepare(&app.scene, app.size, 1.0);
        }
        app.prepare_surfaces(Instant::now());
        if ready(app) {
            break;
        }
        ensure!(Instant::now() < limit, "timed out waiting for application");
        let mut deadline = app.deadline();
        if drive_frames && (app.wants_frame() || motion_pending(app)) {
            if Instant::now() >= next_frame {
                step_frame(app, input)?;
                app.painter.prepare(&app.scene, app.size, 1.0);
                next_frame = Instant::now() + FRAME_STEP;
                continue;
            }
            deadline = Some(deadline.map_or(next_frame, |at| at.min(next_frame)));
        }
        let next = deadline.context("no events pending")?;
        std::thread::park_timeout(next.min(limit).saturating_duration_since(Instant::now()));
    }
    Ok(())
}

fn report_frame(profile: &FrameProfile, step: usize) {
    let frame = profile.take();
    let metric = |get: fn(&StageCounters) -> u64| get(&frame);
    super::telemetry::emit(serde_json::json!({
            "type":"smoke_frame", "window":"main", "step":step, "cold":step == 0,
            "update_us":frame.us(Stage::Update),
            "update_nested":perf::update_nested(metric),
            "layout_us":frame.us(Stage::Layout),
            "layout_nested":perf::layout_nested(metric),
            "scene_encode_us":frame.us(Stage::SceneEncode),
            "cpu_present_us":frame.us(Stage::CpuPresent),
            "work":perf::work(metric),
            "fragment_commit":perf::fragment_commit(metric),
            "painter_sync":perf::painter_sync(metric),
            "layout_work":perf::layout_work(metric)
    }));
}

pub(super) fn run(
    mut app: App,
    package: Option<&Path>,
    storage: &Path,
    mode: Headless<'_>,
) -> Result<()> {
    if matches!(mode, Headless::Inspect | Headless::Smoke(Some(_))) {
        app.enable_tools();
    }
    let profile = (matches!(mode, Headless::Smoke(_))
        && std::env::var("GLUI_PERF").as_deref() == Ok("json"))
    .then(|| {
        let profile = FrameProfile::enabled();
        app.painter.set_profile(profile.clone());
        profile
    });
    app.event("open", "")?;
    let mut input = Input::headless();
    step_frame(&mut app, &mut input)?;
    settled(&mut app, &mut input, false)?;
    if matches!(mode, Headless::Smoke(Some(_))) {
        input.settle_headless(&mut app)?;
    }
    await_motion(&mut app, &mut input)?;
    let mut renderer = VelloCpuImageRenderer::new(app.size.0, app.size.1);
    renderer.set_glyph_caching(super::renderer::cpu_glyph_cache_enabled());
    let mut pixels = Vec::new();
    paint(&mut app, &mut renderer, &mut pixels);
    if let Some(profile) = &profile {
        report_frame(profile, 0);
    }
    let path = match mode {
        Headless::Smoke(Some(path)) => path,
        Headless::Smoke(None) => {
            for node in &app.scene.nodes {
                if !node.text.is_empty() && !access::is_private(&app.scene, node.id) {
                    println!("{}", node.text);
                }
            }
            println!("Mounted {} ({} nodes)", app.title, app.scene.nodes.len());
            return Ok(());
        }
        Headless::Inspect => {
            println!("{}", app.inspect());
            return Ok(());
        }
        Headless::Snapshot(path) => return snapshot(&app, &pixels, path),
        Headless::Bench => {
            let mut times = [0_u64; 15];
            let mut stages = [StageCounters::default(); 15];
            let profile = FrameProfile::enabled();
            app.painter.set_profile(profile.clone());
            let control = app
                .scene
                .nodes
                .iter()
                .find(|n| n.click.is_some())
                .map(|n| n.id);
            let scroll = app
                .scene
                .nodes
                .iter()
                .find(|n| n.attrs.handlers.iter().any(|h| h.name == "wheel"))
                .map(|n| n.id);
            for (i, sample) in times.iter_mut().enumerate() {
                let start = Instant::now();
                let update = profile.enter(Stage::Update);
                app.hovered = control.filter(|_| i % 2 == 0);
                if let Some(id) = scroll {
                    app.dispatch(id, "wheel", if i % 2 == 0 { "0,120" } else { "0,-120" })?;
                }
                step_frame(&mut app, &mut input)?;
                drop(update);
                paint(&mut app, &mut renderer, &mut pixels);
                *sample = start.elapsed().as_micros() as u64;
                stages[i] = profile.take();
            }
            times.sort_unstable();
            let median = |get: fn(&StageCounters) -> u64| {
                let mut values = stages.each_ref().map(get);
                values.sort_unstable();
                values[values.len() / 2]
            };
            let cpu_present_us = median(|c| c.us(Stage::CpuPresent));
            println!(
                "{}",
                serde_json::json!({"schema_version":1, "application":app.namespace, "nodes":app.scene.nodes.len(),
                "backend":"Vello CPU RGBA", "operation": if scroll.is_some() { "wheel" } else { "hover" },
                "size":app.size,"frames":times.len(),"median_us":times[times.len()/2],"max_us":times.last(),
                "p95_us":times[(times.len()*95).div_ceil(100)-1],
                "update_us":median(|c| c.us(Stage::Update)),
                "layout_us":median(|c| c.us(Stage::Layout)),
                "scene_encode_us":median(|c| c.us(Stage::SceneEncode)),
                "present_us":cpu_present_us, "cpu_present_us":cpu_present_us,
                "nodes_styled":median(|c| c.nodes_styled),
                "nodes_style_changed":median(|c| c.nodes_style_changed),
                "text_shaped":median(|c| c.text_shaped)})
            );
            return Ok(());
        }
    };
    // Script actions already paint. Sample at snapshot boundaries without
    // timing PNG encoding or an extra redraw.
    let mut steps =
        std::fs::read_to_string(path).with_context(|| format!("opening {}", path.display()))?;
    let _fixture = if steps.lines().any(|line| line == "http_fixture") {
        let server = fixture::Server::start()?;
        steps = steps.replace("$ORIGIN", &server.origin());
        Some(server)
    } else {
        None
    };
    let initial = steps
        .lines()
        .any(|s| matches!(s, "initial" | "changed"))
        .then(|| pixels.clone());
    let mut held = None;
    for (line, step) in steps.lines().enumerate() {
        if step.is_empty() || step.starts_with('#') {
            continue;
        }
        let (action, arg) = step.split_once(' ').unwrap_or((step, ""));
        if action == "restart" {
            app.event("close", "")?;
            wait_until(&mut app, &mut input, false, |app| !app.effects.pending_io())?;
            ensure!(!app.scene.prevent_close(), "application declined to close");
            let hosts = app.effects.hosts().clone();
            let trace = app.slot_trace.take();
            drop(app);
            let package = crate::application(package)?;
            let effects = super::Effects::at(&package.namespace, storage)?.with_hosts(hosts);
            app = App::new(package, None, 1, effects, "main", trace)?;
            if let Some(profile) = &profile {
                app.painter.set_profile(profile.clone());
            }
            app.enable_tools();
            app.event("open", "")?;
            input = Input::headless();
            step_frame(&mut app, &mut input)?;
            settled(&mut app, &mut input, false)?;
            input.settle_headless(&mut app)?;
            renderer.resize(app.size.0, app.size.1);
            paint(&mut app, &mut renderer, &mut pixels);
            println!("{step}");
            continue;
        }
        let mut execute = || -> Result<()> {
            match action {
                "tick" | "await_motion" => {
                    if action == "tick" {
                        let ms = arg
                            .parse::<u64>()
                            .context("expected integer milliseconds")?;
                        tick(&mut app, &mut input, Duration::from_millis(ms))?;
                    } else {
                        ensure!(arg.is_empty(), "await_motion takes no arguments");
                        await_motion(&mut app, &mut input)?;
                    }
                    paint(&mut app, &mut renderer, &mut pixels);
                    return Ok(());
                }
                "wait" => wait_until(&mut app, &mut input, true, |app| {
                    app.scene
                        .nodes
                        .iter()
                        .any(|n| n.text == arg && !access::is_private(&app.scene, n.id))
                })?,
                "await_idle" => settled(&mut app, &mut input, true)?,
                "reload" => {
                    app.reload(crate::application(package)?)?;
                    let reason = app.remount.take().unwrap();
                    let host = SmokeHost(app.size);
                    input.remount(&mut app, &host, reason, None);
                    app.painter.prepare(&app.scene, app.size, 1.);
                }
                "ime_commit" | "wheel_at" => {
                    use super::input::{CompositionEvent, InputEvent, WheelDelta, WheelPhase};
                    let (name, value) = arg.split_once(" | ").context("expected ID | value")?;
                    let id = named(&app, name)?;
                    let host = SmokeHost(app.size);
                    if action == "ime_commit" {
                        input.access_focus(&mut app, id, &host)?;
                        for e in [
                            CompositionEvent::Enabled,
                            CompositionEvent::Preedit(value.into(), None),
                            CompositionEvent::Commit(value.into()),
                        ] {
                            input.event(&mut app, &host, InputEvent::Composition(e))?;
                        }
                    } else {
                        let (x, y) = app.painter.center(id);
                        let (dx, dy) = value.split_once(',').context("expected dx,dy")?;
                        input.event(
                            &mut app,
                            &host,
                            InputEvent::PointerEntered {
                                position: kurbo::Point::new(x, y),
                            },
                        )?;
                        input.event(
                            &mut app,
                            &host,
                            InputEvent::Wheel {
                                delta: WheelDelta::PixelDelta(kurbo::Point::new(
                                    -dx.parse::<f64>()?,
                                    -dy.parse::<f64>()?,
                                )),
                                phase: WheelPhase::Moved,
                            },
                        )?;
                    }
                }
                "await_surface_ready" | "await_surface_revision" => {
                    let mut args = arg.split_whitespace();
                    let kind = args.next().context("expected surface kind")?;
                    let key = args.next().context("expected surface key")?;
                    let minimum = if action == "await_surface_revision" {
                        args.next()
                            .context("expected minimum revision")?
                            .parse::<u64>()?
                    } else {
                        0
                    };
                    ensure!(args.next().is_none(), "unexpected surface wait argument");
                    let limit = Instant::now() + Duration::from_secs(5);
                    loop {
                        app.tick(&mut input)?;
                        input.settle_headless(&mut app)?;
                        app.painter.prepare(&app.scene, app.size, 1.);
                        let now = Instant::now();
                        app.prepare_surfaces(now);
                        let status = app.surface_status(kind, key);
                        if surface_ready(status.as_ref(), minimum).with_context(|| {
                            format!("waiting for surface {kind}:{key} revision >= {minimum}")
                        })? {
                            break;
                        }
                        ensure!(
                            now < limit,
                            "waiting for surface {kind}:{key} revision >= {minimum}: {status:?}"
                        );
                        let next = app
                            .deadline()
                            .unwrap_or(limit)
                            .min(limit)
                            .min(now + FRAME_STEP);
                        std::thread::park_timeout(next.saturating_duration_since(Instant::now()));
                    }
                }
                "http_fixture" => return Ok(()),
                "frame" => {
                    let (w, h) = arg.split_once('x').context("expected WIDTHxHEIGHT")?;
                    let (w, h) = (w.parse::<u32>()?, h.parse::<u32>()?);
                    ensure!(
                        (1..=8192).contains(&w) && (1..=8192).contains(&h) && w * h <= 16_777_216,
                        "invalid frame size"
                    );
                    app.size = (w, h);
                    renderer.resize(w, h);
                    app.event("resize", &format!("{w},{h}"))?;
                }
                "drag" | "drag_cancel" => {
                    let (from, to) = arg.split_once(" | ").context("expected FROM | TO")?;
                    let (to, frames) = match to.split_once(" | ") {
                        Some((to, frames)) => (to, frames.parse::<u16>()?),
                        None => (to, 0),
                    };
                    let (from, to) = (named(&app, from)?, named(&app, to)?);
                    input.drag_to(&mut app, from, to)?;
                    input.settle_headless(&mut app)?;
                    paint(&mut app, &mut renderer, &mut pixels);
                    for _ in 0..frames {
                        let Some(at) = input.deadline() else { break };
                        input.tick(&mut app, None, at)?;
                        input.settle_headless(&mut app)?;
                    }
                    input.end_drag(&mut app, action == "drag_cancel")?;
                }
                "dispatch" | "wheel" => {
                    let (target, rest) = arg
                        .split_once(" | ")
                        .context("expected ID | event | value")?;
                    let (event, payload) = if action == "wheel" {
                        ("wheel", rest)
                    } else {
                        rest.split_once(" | ")
                            .unwrap_or((rest.trim_end_matches(" |"), ""))
                    };
                    let id = named(&app, target)?;
                    ensure!(!app.scene.blocked(id), "blocked dispatch target");
                    if !app.dispatch(id, event, payload)? && event == "wheel" {
                        let (x, y) = app.painter.center(id);
                        let (dx, dy) = payload.split_once(',').context("expected dx,dy")?;
                        app.painter.scroll_xy_at(x, y, dx.parse()?, dy.parse()?);
                    }
                }
                "max_nodes" => {
                    ensure!(
                        app.scene.nodes.len() <= arg.parse::<usize>()?,
                        "too many mounted nodes: {}",
                        app.scene.nodes.len()
                    );
                    return Ok(());
                }
                "repeat" => {
                    let (n, name) = arg.split_once(" | ").context("expected COUNT | ID")?;
                    let count: usize = n.parse()?;
                    ensure!((1..=100_000).contains(&count), "invalid event count");
                    for _ in 0..count {
                        let id = named(&app, name)?;
                        ensure!(!app.scene.blocked(id), "blocked control");
                        activate(&mut app, id, "click", "")?;
                    }
                }
                "rewind" => app.rewind(arg.parse()?)?,
                "resume" => app.resume_live()?,
                "debug" => ensure!(app.debug_key(arg)?, "unknown debugger shortcut"),
                "recover" => {
                    let (name, reason) = arg.split_once(" | ").context("expected ID | reason")?;
                    let id = named(&app, name)?;
                    let error = activate(&mut app, id, "click", "")
                        .err()
                        .context("expected runtime error")?;
                    ensure!(
                        format!("{error:#}").contains(reason),
                        "unexpected runtime error: {error:#}"
                    );
                    app.handle_error(error);
                    app.debug_key("Escape")?;
                }
                "snapshot" => {
                    snapshot(&app, &pixels, Path::new(arg))?;
                    if let Some(profile) = &profile {
                        report_frame(profile, line + 1);
                    }
                    return Ok(());
                }
                "matches" => {
                    let expected = image::open(
                        path.parent()
                            .context("missing scenario directory")?
                            .join(arg),
                    )?
                    .into_rgba8();
                    ensure!(
                        expected.dimensions() == app.size && expected.as_raw() == &pixels,
                        "snapshot mismatch"
                    );
                    return Ok(());
                }
                "a11y" | "a11y_focused" | "selection" | "scroll_pos" => {
                    return semantic(&app, &input, action, arg);
                }
                "focused" => {
                    ensure!(app.focused == Some(named(&app, arg)?), "wrong focus target");
                    return Ok(());
                }
                "focus" | "blur" => {
                    let id = named(&app, arg)?;
                    if action == "focus" {
                        input.focus_headless(&mut app, Some(id))?;
                    } else {
                        ensure!(app.focused == Some(id), "not focused");
                        input.focus_headless(&mut app, None)?;
                    }
                }
                "click_id" => {
                    let id = named(&app, arg)?;
                    hit(&mut app, id)?;
                    activate(&mut app, id, "click", "")?;
                }
                "key" | "input_at" | "event" | "platform" => {
                    let (name, value) = arg.split_once(" | ").context("expected name | value")?;
                    if action == "platform" {
                        app.platform(name, value)?;
                    } else if action == "event" {
                        app.event(name, value)?;
                    } else {
                        let id = named(&app, name)?;
                        input.focus_headless(&mut app, Some(id))?;
                        if action == "input_at" {
                            input.fill(&mut app, id, value)?;
                        } else {
                            input.press(&mut app, value)?;
                        }
                    }
                }
                "click" => {
                    let id = app
                        .scene
                        .nodes
                        .iter()
                        .find(|n| n.kind == Kind::Button && n.text == arg)
                        .with_context(|| format!("missing button: {arg}"))?
                        .id;
                    hit(&mut app, id)?;
                    activate(&mut app, id, "click", "")?;
                }
                "input" | "submit" => {
                    let id = app
                        .scene
                        .nodes
                        .iter()
                        .find(|n| n.kind == Kind::Input)
                        .context("missing input")?
                        .id;
                    hit(&mut app, id)?;
                    if action == "input" {
                        input.fill(&mut app, id, arg)?;
                    } else {
                        activate(&mut app, id, "submit", "")?;
                    }
                }
                "image" => {
                    settled(&mut app, &mut input, false)?;
                    let id = app
                        .scene
                        .nodes
                        .iter()
                        .find(|node| node.attrs.label == arg)
                        .with_context(|| format!("missing image: {arg}"))?
                        .id;
                    app.painter.reveal(id);
                    ensure!(
                        app.painter.has_raster(id) && app.painter.visible_rect(id).is_some(),
                        "image not decoded or visible: {arg}"
                    );
                }
                "see" => {
                    find(&app.scene, arg)?;
                    return Ok(());
                }
                "absent" => {
                    ensure!(
                        !app.scene
                            .nodes
                            .iter()
                            .any(|n| n.text == arg && !access::is_private(&app.scene, n.id)),
                        "unexpected label {arg}"
                    );
                    return Ok(());
                }
                "before" => {
                    let (left, right) = arg.split_once(" | ").context("expected two labels")?;
                    ensure!(
                        find(&app.scene, left)? < find(&app.scene, right)?,
                        "wrong row order"
                    );
                    return Ok(());
                }
                "pin" => {
                    held = Some(app.scene.nodes[find(&app.scene, arg)?].id);
                    return Ok(());
                }
                "stable" => {
                    ensure!(
                        held == Some(app.scene.nodes[find(&app.scene, arg)?].id),
                        "node identity changed"
                    );
                    return Ok(());
                }
                "initial" | "changed" => {
                    ensure!(
                        (initial.as_ref() == Some(&pixels)) == (action == "initial"),
                        "unexpected pixels"
                    );
                    return Ok(());
                }
                _ => bail!("unknown smoke action {action}"),
            }
            if !matches!(action, "wait" | "await_idle")
                && (app.wants_frame() || motion_pending(&app))
            {
                tick(&mut app, &mut input, FRAME_STEP)?;
            } else {
                input.settle_headless(&mut app)?;
            }
            paint(&mut app, &mut renderer, &mut pixels);
            Ok(())
        };
        execute().with_context(|| format!("{}:{}: {action}", path.display(), line + 1))?;
        println!("{}: {action}", line + 1);
    }
    app.event("close", "")?;
    wait_until(&mut app, &mut input, false, |app| !app.effects.pending_io())?;
    println!("Glui native smoke OK: {}", app.title);
    Ok(())
}

#[test]
fn explicit_motion_steps_do_not_drive_perpetual_frames_while_waiting() -> Result<()> {
    use glui_bytecode::{Content, Op, Slot, SlotKind, abi::Subscription};

    let mut package = super::input::editor_package();
    package.program.functions[1]
        .code
        .insert(0, Op::IntToString(1, 1));
    package.program.slots.push(Slot {
        function: 3,
        reads: None,
        owner: 0,
        inputs: vec![],
        kind: SlotKind::Binding,
    });
    package.template.subs[0].sites.push(glui_bytecode::Site {
        parent: Some(0),
        content: Content::Element {
            kind: Kind::Text,
            style: 0,
            text: String::new(),
            placeholder: String::new(),
            binding: Some(0),
            click: None,
            input: None,
        },
        modifiers: vec![],
    });
    package.program.functions[2].code = vec![
        Op::Closure(1, 3, vec![]),
        Op::MakeVariant(2, Subscription::Frame as u16, vec![1]),
        Op::Return(2),
    ];
    let dir = tempfile::tempdir()?;
    let effects = super::Effects::at(&package.namespace, dir.path())?;
    let app = App::new(package, None, 1, effects, "main", None)?;
    let script = dir.path().join("clock.smoke");
    std::fs::write(
        &script,
        "see 16\ntick 0\nsee 16\ntick 50\nsee 66\nawait_motion\nsee 66\nplatform motion | reduced\nsee 82\nplatform motion | full\nsee 98\n",
    )?;
    run(app, None, dir.path(), Headless::Smoke(Some(&script)))
}
