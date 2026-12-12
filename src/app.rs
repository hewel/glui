use anyhow::{Context, Result, bail, ensure};
use anyrender::ImageRenderer;
use anyrender_vello_cpu::VelloCpuImageRenderer;
use peniko::Color;

use crate::bytecode::Package;
use crate::machine::Machine;
use crate::template::{self, Kind, Node, Template};

mod paint;
mod window;

const SIZE: (u32, u32) = (420, 300);

struct Scene {
    nodes: Vec<Node>,
    styles: Vec<Style>,
    bindings: Vec<(usize, usize)>,
}

#[derive(Clone, Copy)]
struct Style {
    bg: Option<Color>,
    hover_bg: Option<Color>,
    color: Option<Color>,
    size: Option<f32>,
    padding: f32,
    gap: f32,
    radius: f32,
    width: Option<f32>,
    height: Option<f32>,
}

impl From<template::Style> for Style {
    fn from(s: template::Style) -> Self {
        let rgb = |value: u32| {
            let [_, r, g, b] = value.to_be_bytes();
            Color::from_rgb8(r, g, b)
        };
        Self {
            bg: s.bg.map(rgb),
            hover_bg: s.hover_bg.map(rgb),
            color: s.color.map(rgb),
            size: s.size.map(f32::from),
            padding: s.padding.into(),
            gap: s.gap.into(),
            radius: s.radius.into(),
            width: s.width.map(f32::from),
            height: s.height.map(f32::from),
        }
    }
}

struct App {
    vm: Machine,
    scene: Scene,
    painter: paint::Painter,
    hovered: Option<usize>,
    focused: Option<usize>,
    pressed: Option<usize>,
}

pub(super) fn run(package: Package, smoke: bool) -> Result<()> {
    let Template {
        nodes,
        styles,
        bindings,
    } = package.template;
    ensure!(!nodes.is_empty(), "empty UI template");
    for (i, node) in nodes.iter().enumerate() {
        ensure!(node.style < styles.len(), "invalid style on node {i}");
        ensure!(
            match node.parent {
                None => i == 0 && matches!(node.kind, Kind::Column | Kind::Row),
                Some(p) => p < i && matches!(nodes[p].kind, Kind::Column | Kind::Row),
            },
            "invalid parent on node {i}"
        );
        ensure!(
            node.click.is_some() == (node.kind == Kind::Button),
            "invalid button binding on node {i}"
        );
    }
    for &(index, _) in &bindings {
        ensure!(
            nodes
                .get(index)
                .is_some_and(|node| matches!(node.kind, Kind::Text | Kind::Button)),
            "invalid text node {index}"
        );
    }
    let mut app = App {
        vm: Machine::new(package.program)?,
        scene: Scene {
            nodes,
            styles: styles.into_iter().map(Style::from).collect(),
            bindings,
        },
        painter: paint::Painter::default(),
        hovered: None,
        focused: None,
        pressed: None,
    };
    app.refresh()?;
    if smoke { app.smoke() } else { window::run(app) }
}

impl App {
    fn activate(&mut self, index: usize) -> Result<()> {
        let id = self.scene.nodes[index]
            .click
            .context("missing click binding")?;
        self.vm.click(id)?;
        self.refresh()
    }

    fn refresh(&mut self) -> Result<()> {
        for &(node, slot) in &self.scene.bindings {
            let next = self.vm.text(slot)?;
            let current = &mut self.scene.nodes[node].text;
            if current != next {
                next.clone_into(current);
                self.painter.invalidate(node);
            }
        }
        Ok(())
    }

    fn smoke(mut self) -> Result<()> {
        let [(value, _)] = self.scene.bindings.as_slice() else {
            bail!("expected one counter binding")
        };
        let value = *value;
        let mut renderer = VelloCpuImageRenderer::new(SIZE.0, SIZE.1);
        let mut frame = Vec::new();
        let render =
            |app: &mut Self, renderer: &mut VelloCpuImageRenderer, buffer: &mut Vec<u8>| {
                renderer.reset();
                renderer.render_to_vec(
                    |target| {
                        app.painter
                            .paint(&app.scene, target, SIZE, 1.0, None, None, None);
                    },
                    buffer,
                );
            };
        render(&mut self, &mut renderer, &mut frame);
        ensure!(
            self.scene.nodes[value].text == "0",
            "expected zero on mount"
        );
        let initial = frame.clone();
        for (label, expected) in [
            ("增加", "1"),
            ("减少", "0"),
            ("减少", "-1"),
            ("归零", "0"),
            ("归零", "0"),
        ] {
            let id = self
                .scene
                .nodes
                .iter()
                .position(|n| n.click.is_some() && n.text == label)
                .with_context(|| format!("missing button: {label}"))?;
            let (x, y) = self.painter.center(id);
            ensure!(self.painter.hit(x, y) == Some(id), "missed {label}");
            self.activate(id)?;
            render(&mut self, &mut renderer, &mut frame);
            ensure!(
                self.scene.nodes[value].text == expected,
                "wrong value after {label}"
            );
            ensure!(
                (frame == initial) == (expected == "0"),
                "wrong pixels after {label}"
            );
            println!("{label} → {expected}");
        }
        println!(
            "Gleam native smoke OK: {} nodes, {} styles, {} text binding",
            self.scene.nodes.len(),
            self.scene.styles.len(),
            self.scene.bindings.len()
        );
        Ok(())
    }
}
