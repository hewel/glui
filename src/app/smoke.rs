use std::{
    path::Path,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail, ensure};
use anyrender::ImageRenderer;
use anyrender_vello_cpu::VelloCpuImageRenderer;

use super::{App, Kind, NodeId, Scene};

fn find(scene: &Scene, label: &str) -> Result<usize> {
    scene
        .nodes
        .iter()
        .position(|n| n.text == label)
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

fn focus(app: &mut App, target: Option<NodeId>) -> Result<()> {
    if target != app.focused {
        if let Some(id) = app.focused.take() {
            app.dispatch(id, "blur", "")?;
        }
        if let Some(id) = target {
            ensure!(!app.scene.blocked(id), "focus target is not available");
            app.focused = Some(id);
            app.dispatch(id, "focus", "")?;
        }
    }
    Ok(())
}

fn activate(app: &mut App, id: NodeId) -> Result<()> {
    let name = if app.scene.node(id).is_some_and(|n| n.kind == Kind::Input) {
        "submit"
    } else {
        "click"
    };
    if !app.dispatch(id, name, "")? && app.scene.node(id).is_some_and(|n| n.click.is_some()) {
        app.activate(id)?;
    }
    Ok(())
}

fn wait_until(app: &mut App, ready: impl Fn(&App) -> bool) -> Result<()> {
    let limit = Instant::now() + Duration::from_secs(5);
    while !ready(app) {
        app.tick()?;
        if ready(app) {
            break;
        }
        ensure!(Instant::now() < limit, "timed out waiting for application");
        let next = app.deadline().context("no events pending")?;
        std::thread::park_timeout(next.min(limit).saturating_duration_since(Instant::now()));
    }
    Ok(())
}

pub(super) fn run(
    mut app: App,
    package: &Path,
    storage: &Path,
    scenario: Option<&Path>,
) -> Result<()> {
    app.event("open", "")?;
    wait_until(&mut app, |app| !app.effects.pending_io())?;
    let mut renderer = VelloCpuImageRenderer::new(app.size.0, app.size.1);
    let mut render = |app: &mut App, pixels: &mut Vec<u8>| {
        renderer.reset();
        renderer.render_to_vec(
            |target| {
                app.painter
                    .paint(&app.scene, target, app.size, 1.0, None, None, None);
            },
            pixels,
        );
    };
    let mut pixels = Vec::new();
    render(&mut app, &mut pixels);
    let Some(path) = scenario else {
        for node in &app.scene.nodes {
            if !node.text.is_empty() {
                println!("{}", node.text);
            }
        }
        println!("Mounted {} ({} nodes)", app.title, app.scene.nodes.len());
        return Ok(());
    };
    let steps =
        std::fs::read_to_string(path).with_context(|| format!("opening {}", path.display()))?;
    let initial = pixels.clone();
    let mut held = None;
    for (line, step) in steps.lines().enumerate() {
        if step.is_empty() || step.starts_with('#') {
            continue;
        }
        let (action, arg) = step.split_once(' ').unwrap_or((step, ""));
        if action == "restart" {
            app.event("close", "")?;
            wait_until(&mut app, |app| !app.effects.pending_io())?;
            ensure!(!app.scene.prevent_close(), "application declined to close");
            drop(app);
            let package = crate::load(package)?;
            let effects = super::Effects::at(&package.namespace, storage)?;
            app = App::new(package, None, 1, effects)?;
            app.event("open", "")?;
            wait_until(&mut app, |app| !app.effects.pending_io())?;
            render(&mut app, &mut pixels);
            println!("{step}");
            continue;
        }
        let mut execute = || -> Result<()> {
            match action {
                "wait" => wait_until(&mut app, |app| {
                    app.scene.nodes.iter().any(|n| n.text == arg)
                })?,
                "await_idle" => wait_until(&mut app, |app| app.effects.is_idle())?,
                "focused" => {
                    ensure!(app.focused == Some(named(&app, arg)?), "wrong focus target");
                    return Ok(());
                }
                "focus" | "blur" => {
                    let id = named(&app, arg)?;
                    if action == "focus" {
                        focus(&mut app, Some(id))?;
                    } else {
                        ensure!(app.focused == Some(id), "not focused");
                        focus(&mut app, None)?;
                    }
                }
                "click_id" => {
                    let id = named(&app, arg)?;
                    hit(&mut app, id)?;
                    activate(&mut app, id)?;
                }
                "key" | "input_at" | "event" => {
                    let (name, value) = arg.split_once(" | ").context("expected name | value")?;
                    if action == "event" {
                        app.event(name, value)?;
                    } else {
                        let id = named(&app, name)?;
                        focus(&mut app, Some(id))?;
                        if action == "input_at" {
                            app.input(id, value.to_owned())?;
                        } else {
                            if !app.dispatch(id, "key_down", value)? {
                                app.event("key", value)?;
                                if matches!(value, "Enter" | "Space") && !app.scene.blocked(id) {
                                    activate(&mut app, id)?;
                                }
                            }
                            app.dispatch(id, "key_up", value)?;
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
                    activate(&mut app, id)?;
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
                        app.input(id, arg.to_owned())?;
                    } else {
                        activate(&mut app, id)?;
                    }
                }
                "image" => {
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
                        !app.scene.nodes.iter().any(|n| n.text == arg),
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
                        (initial == pixels) == (action == "initial"),
                        "unexpected pixels"
                    );
                    return Ok(());
                }
                _ => bail!("unknown smoke action {action}"),
            }
            render(&mut app, &mut pixels);
            Ok(())
        };
        execute().with_context(|| format!("{}:{}: {step}", path.display(), line + 1))?;
        println!("{step}");
    }
    app.event("close", "")?;
    wait_until(&mut app, |app| !app.effects.pending_io())?;
    println!("Gleam native smoke OK: {}", app.title);
    Ok(())
}
