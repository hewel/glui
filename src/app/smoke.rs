use std::path::Path;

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
    app.painter.reveal(id);
    let (x, y) = app.painter.center(id);
    ensure!(app.painter.hit(x, y) == Some(id), "control is not hittable");
    Ok(())
}

pub(super) fn run(mut app: App, scenario: Option<&Path>) -> Result<()> {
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
        let mut execute = || -> Result<()> {
            match action {
                "click" => {
                    let id = app
                        .scene
                        .nodes
                        .iter()
                        .find(|n| n.kind == Kind::Button && n.text == arg)
                        .with_context(|| format!("missing button: {arg}"))?
                        .id;
                    hit(&mut app, id)?;
                    app.activate(id)?;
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
                        app.activate(id)?;
                    }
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
    println!("Gleam native smoke OK: {}", app.title);
    Ok(())
}
