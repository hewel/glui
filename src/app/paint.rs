use anyrender::{AntiAliasing, Glyph, GlyphPixelSnap, PaintScene};
use kurbo::{Affine, Point, Rect, Stroke, Vec2};
use parley::{
    Alignment, AlignmentOptions, FontContext, Layout, LayoutContext, PositionedLayoutItem,
    StyleProperty,
};
use peniko::{Color, Fill};
use taffy::prelude::{
    AlignItems, AvailableSpace, Display, FlexDirection, JustifyContent, NodeId, Rect as FlexRect,
    Size, Style as FlexStyle, TaffyTree, auto, length,
};

use super::{Kind, Scene};

const AA: AntiAliasing = AntiAliasing::Enabled;

#[derive(Default)]
struct PaintedNode {
    rect: Rect,
    actionable: bool,
    label: Layout<()>,
    wrap_width: Option<f32>,
    dirty: bool,
}

#[derive(Default)]
pub(crate) struct Painter {
    fonts: FontContext,
    text: LayoutContext<()>,
    tree: TaffyTree<()>,
    ids: Vec<NodeId>,
    nodes: Vec<PaintedNode>,
    viewport: Option<((u32, u32), f64)>,
}

impl Painter {
    pub(crate) fn invalidate(&mut self, index: usize) {
        if let Some(item) = self.nodes.get_mut(index) {
            item.dirty = true;
        }
    }

    pub(crate) fn paint(
        &mut self,
        scene: &Scene,
        target: &mut impl PaintScene,
        size: (u32, u32),
        scale: f64,
        hovered: Option<usize>,
        focused: Option<usize>,
        pressed: Option<usize>,
    ) {
        if self.viewport != Some((size, scale)) || self.nodes.iter().any(|item| item.dirty) {
            self.layout(scene, size, scale);
        }
        let root = scene.styles[scene.nodes[0].style];
        let canvas = root.bg.unwrap_or(Color::WHITE);
        let bounds = Rect::new(0.0, 0.0, f64::from(size.0), f64::from(size.1));
        target.fill(Fill::NonZero, Affine::IDENTITY, canvas, None, &bounds, AA);

        for (index, node) in scene.nodes.iter().enumerate().skip(1) {
            let style = scene.styles[node.style];
            let item = &self.nodes[index];
            let radius = f64::from(style.radius) * scale;
            let rect = item.rect;
            let bg = if hovered == Some(index) {
                style.hover_bg.or(style.bg)
            } else {
                style.bg
            };
            let surface = bg.unwrap_or(canvas);
            let down = pressed == Some(index);
            if bg.is_some() || down {
                let shape = rect.to_rounded_rect(radius);
                if let Some(bg) = bg {
                    target.fill(Fill::NonZero, Affine::IDENTITY, bg, None, &shape, AA);
                }
                if down {
                    target.fill(
                        Fill::NonZero,
                        Affine::IDENTITY,
                        contrast_ink(surface).with_alpha(0.12),
                        None,
                        &shape,
                        AA,
                    );
                }
            }
            if matches!(node.kind, Kind::Button | Kind::Text) {
                let ink = style
                    .color
                    .or(root.color)
                    .unwrap_or_else(|| contrast_ink(surface));
                paint_label(target, item, ink);
            }
            if focused == Some(index) {
                // Inset the ring so a neighboring box can't paint over it.
                let inset = 2.0 * scale;
                let outline = rect
                    .inflate(-inset, -inset)
                    .to_rounded_rect((radius - inset).max(0.0));
                target.stroke(
                    &Stroke::new(2.0 * scale),
                    Affine::IDENTITY,
                    contrast_ink(surface),
                    None,
                    &outline,
                    AA,
                );
            }
        }
    }

    fn layout(&mut self, scene: &Scene, size: (u32, u32), scale: f64) {
        let viewport = Size {
            width: size.0 as f32,
            height: size.1 as f32,
        };
        let zoom = scale as f32;
        let rescale = self.viewport.is_none_or(|(_, old)| old != scale);
        self.viewport = Some((size, scale));
        self.nodes
            .resize_with(scene.nodes.len(), PaintedNode::default);
        for (index, node) in scene.nodes.iter().enumerate() {
            let item = &mut self.nodes[index];
            if index != 0 && !rescale && !item.dirty {
                continue;
            }
            item.dirty = false;
            item.actionable = node.click.is_some();
            let style = scene.styles[node.style];
            let width = style.width.map(|value| value * zoom);
            let height = style.height.map(|value| value * zoom);
            let padding = style.padding * zoom;
            let mut flex = FlexStyle {
                display: Display::Flex,
                align_items: AlignItems::CENTER,
                justify_content: JustifyContent::CENTER,
                flex_shrink: 0.0,
                ..FlexStyle::default()
            };
            if matches!(node.kind, Kind::Column | Kind::Row) {
                flex.flex_direction = if node.kind == Kind::Row {
                    FlexDirection::Row
                } else {
                    FlexDirection::Column
                };
                flex.padding = FlexRect::length(padding);
                flex.gap = Size::length(style.gap * zoom);
                flex.size = if index == 0 {
                    viewport.map(length)
                } else {
                    Size {
                        width: width.map_or_else(auto, length),
                        height: height.map_or_else(auto, length),
                    }
                };
            } else {
                let mut builder = self
                    .text
                    .ranged_builder(&mut self.fonts, &node.text, zoom, true);
                if let Some(font_size) = style.size {
                    builder.push_default(StyleProperty::FontSize(font_size));
                }
                builder.build_into(&mut item.label, &node.text);
                item.wrap_width = width.map(|value| (value - 2.0 * padding).max(0.0));
                item.label.set_alignment(
                    Alignment::Center,
                    AlignmentOptions {
                        align_when_overflowing: true,
                        ..AlignmentOptions::default()
                    },
                );
                item.label.break_all_lines(item.wrap_width);
                flex.size = Size {
                    width: length(width.unwrap_or_else(|| item.label.width() + 2.0 * padding)),
                    height: length(height.unwrap_or_else(|| item.label.height() + 2.0 * padding)),
                };
            }
            if let Some(&id) = self.ids.get(index) {
                self.tree.set_style(id, flex).unwrap();
            } else {
                let id = self.tree.new_leaf(flex).unwrap();
                if let Some(parent) = node.parent {
                    self.tree.add_child(self.ids[parent], id).unwrap();
                }
                self.ids.push(id);
            }
        }
        self.tree
            .compute_layout(self.ids[0], viewport.map(AvailableSpace::Definite))
            .unwrap();

        for (index, node) in scene.nodes.iter().enumerate() {
            let layout = self.tree.layout(self.ids[index]).unwrap();
            let origin = node
                .parent
                .map_or(Point::ORIGIN, |parent| self.nodes[parent].rect.origin());
            self.nodes[index].rect = Rect::from_origin_size(
                origin + Vec2::new(f64::from(layout.location.x), f64::from(layout.location.y)),
                (f64::from(layout.size.width), f64::from(layout.size.height)),
            );
        }
    }

    pub(crate) fn hit(&self, x: f64, y: f64) -> Option<usize> {
        self.nodes
            .iter()
            .rposition(|item| item.actionable && item.rect.contains((x, y)))
    }

    pub(crate) fn center(&self, index: usize) -> (f64, f64) {
        let center = self.nodes[index].rect.center();
        (center.x, center.y)
    }
}

fn paint_label(target: &mut impl PaintScene, item: &PaintedNode, ink: Color) {
    let label = &item.label;
    let width = f64::from(item.wrap_width.unwrap_or_else(|| label.width()));
    let height = f64::from(label.height());
    let center = item.rect.center();
    let origin = Affine::translate((center.x - width / 2.0, center.y - height / 2.0));
    let clip = f64::from(label.width()) > item.rect.width() || height > item.rect.height();
    if clip {
        target.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &item.rect);
    }
    for line in label.lines() {
        for entry in line.items() {
            if let PositionedLayoutItem::GlyphRun(glyphs) = entry {
                let run = glyphs.run();
                target.draw_glyphs(
                    run.font(),
                    run.font_size(),
                    GlyphPixelSnap::Hinted,
                    bytemuck::cast_slice(run.normalized_coords()),
                    Vec2::ZERO,
                    Fill::NonZero,
                    ink,
                    1.0,
                    origin,
                    None,
                    glyphs.positioned_glyphs().map(|glyph| Glyph {
                        id: glyph.id.into(),
                        x: glyph.x,
                        y: glyph.y,
                    }),
                    AA,
                );
            }
        }
    }
    if clip {
        target.pop_layer();
    }
}

fn contrast_ink(surface: Color) -> Color {
    if surface.split().0.relative_luminance() > 0.179 {
        Color::BLACK
    } else {
        Color::WHITE
    }
}
