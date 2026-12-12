use std::collections::HashMap;

use anyrender::{AntiAliasing, Glyph, GlyphPixelSnap, PaintScene};
use kurbo::{Affine, Line, Point, Rect, Stroke, Vec2};
use parley::{
    Affinity, Alignment, AlignmentOptions, Cursor, FontContext, Layout, LayoutContext,
    PositionedLayoutItem, StyleProperty,
};
use peniko::{Color, Fill};
use taffy::prelude::{
    AlignItems, AvailableSpace, Display, FlexDirection, JustifyContent, NodeId as TaffyId,
    Rect as FlexRect, Size, Style as FlexStyle, TaffyTree, TraversePartialTree, auto, length,
};

use super::{Kind, Node, NodeId, Scene, Style};

const AA: AntiAliasing = AntiAliasing::Enabled;

struct PaintedNode {
    taffy: TaffyId,
    children: Vec<TaffyId>,
    kind: Option<Kind>,
    rect: Rect,
    label: Layout<()>,
    wrap_width: Option<f32>,
    dirty: bool,
    seen: bool,
}

struct Preedit {
    id: NodeId,
    text: String,
    cursor: Option<usize>,
    label: Layout<()>,
    combined: String,
    dirty: bool,
}

#[derive(Default)]
pub(crate) struct Painter {
    fonts: FontContext,
    text: LayoutContext<()>,
    tree: TaffyTree<()>,
    nodes: HashMap<NodeId, PaintedNode>,
    hits: Vec<NodeId>,
    viewport: Option<((u32, u32), f64)>,
    bounds: Rect,
    structure_dirty: bool,
    layout_dirty: bool,
    scroll: f64,
    max_scroll: f64,
    preedit: Option<Preedit>,
}

impl Painter {
    pub(crate) fn invalidate(&mut self, id: NodeId) {
        if let Some(item) = self.nodes.get_mut(&id) {
            item.dirty = true;
            self.layout_dirty = true;
        }
        if let Some(preedit) = self.preedit.as_mut().filter(|preedit| preedit.id == id) {
            preedit.dirty = true;
        }
    }

    pub(crate) fn structure_changed(&mut self) {
        self.structure_dirty = true;
        self.layout_dirty = true;
    }

    pub(super) fn set_preedit(&mut self, id: NodeId, text: String, cursor: Option<usize>) {
        if text.is_empty() {
            self.clear_preedit();
        } else if let Some(preedit) = self.preedit.as_mut().filter(|preedit| preedit.id == id) {
            preedit.text = text;
            preedit.cursor = cursor;
            preedit.dirty = true;
        } else {
            self.preedit = Some(Preedit {
                id,
                text,
                cursor,
                label: Layout::default(),
                combined: String::new(),
                dirty: true,
            });
        }
    }

    pub(super) fn is_composing(&self) -> bool {
        self.preedit.is_some()
    }

    pub(super) fn clear_preedit(&mut self) -> bool {
        self.preedit.take().is_some()
    }

    pub(super) fn prepare(&mut self, scene: &Scene, size: (u32, u32), scale: f64) {
        if self.layout_dirty || self.viewport != Some((size, scale)) {
            self.layout(scene, size, scale);
        }
    }

    pub(super) fn scroll_by(&mut self, pixels: f64) -> bool {
        let old = self.scroll;
        self.scroll = (old + pixels).clamp(0.0, self.max_scroll);
        old != self.scroll
    }

    pub(super) fn reveal(&mut self, id: NodeId) {
        let rect = self.nodes[&id].rect;
        let top = self.scroll;
        let bottom = top + self.bounds.height();
        if rect.y0 < top || rect.height() > self.bounds.height() {
            self.scroll_by(rect.y0 - top);
        } else if rect.y1 > bottom {
            self.scroll_by(rect.y1 - bottom);
        }
    }

    pub(super) fn visible_rect(&self, id: NodeId) -> Option<Rect> {
        let rect = self
            .on_screen(self.nodes.get(&id)?.rect)
            .intersect(self.bounds);
        (rect.width() > 0.0 && rect.height() > 0.0).then_some(rect)
    }

    fn on_screen(&self, rect: Rect) -> Rect {
        rect + Vec2::new(0.0, -self.scroll)
    }

    pub(crate) fn paint(
        &mut self,
        scene: &Scene,
        target: &mut impl PaintScene,
        size: (u32, u32),
        scale: f64,
        hovered: Option<NodeId>,
        focused: Option<NodeId>,
        pressed: Option<NodeId>,
    ) {
        self.prepare(scene, size, scale);
        let root = scene.nodes[0].style;
        let canvas = root.bg.unwrap_or(Color::WHITE);
        let bounds = self.bounds;
        target.fill(Fill::NonZero, Affine::IDENTITY, canvas, None, &bounds, AA);

        if let Some(preedit) = self
            .preedit
            .as_mut()
            .filter(|preedit| preedit.dirty && focused == Some(preedit.id))
            && let Some(node) = scene.node(preedit.id)
        {
            preedit.combined.clear();
            preedit.combined.push_str(&node.text);
            preedit.combined.push_str(&preedit.text);
            shape_label(
                &mut self.text,
                &mut self.fonts,
                &mut preedit.label,
                &preedit.combined,
                node.style,
                scale as f32,
                None,
                Some(node.text.len()),
            );
            preedit.dirty = false;
        }

        target.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &bounds);
        for node in scene.nodes.iter().skip(1) {
            let style = node.style;
            let item = &self.nodes[&node.id];
            let radius = f64::from(style.radius) * scale;
            let rect = self.on_screen(item.rect);
            let visible = rect.intersect(bounds);
            if visible.width() <= 0.0 || visible.height() <= 0.0 {
                continue;
            }
            let bg = if hovered == Some(node.id) {
                style.hover_bg.or(style.bg)
            } else {
                style.bg
            };
            let surface = bg.unwrap_or(canvas);
            let down = pressed == Some(node.id);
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
            if matches!(node.kind, Kind::Button | Kind::Text | Kind::Input) {
                let ink = style
                    .color
                    .or(root.color)
                    .unwrap_or_else(|| contrast_ink(surface));
                if node.kind == Kind::Input {
                    let selected = focused == Some(node.id);
                    let preedit = self
                        .preedit
                        .as_ref()
                        .filter(|preedit| selected && preedit.id == node.id);
                    let label = preedit.map_or(&item.label, |preedit| &preedit.label);
                    let cursor = selected.then(|| match preedit {
                        Some(preedit) => (
                            node.text.len() + preedit.cursor.unwrap_or(preedit.text.len()),
                            preedit.cursor.is_some(),
                        ),
                        None => (node.text.len(), true),
                    });
                    let hint_ink = (preedit.is_none() && shows_placeholder(node))
                        .then(|| placeholder_ink(surface));
                    paint_input(target, label, rect, style, scale, cursor, ink, hint_ink);
                } else {
                    paint_label(target, item, rect, style, scale, ink);
                }
            }
            if focused == Some(node.id) && rect.width().min(rect.height()) > 4.0 * scale {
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
        target.pop_layer();
    }

    fn sync_tree(&mut self, scene: &Scene) {
        for node in &scene.nodes {
            let item = self.nodes.entry(node.id).or_insert_with(|| PaintedNode {
                taffy: self.tree.new_leaf(FlexStyle::default()).unwrap(),
                children: Vec::new(),
                kind: None,
                rect: Rect::ZERO,
                label: Layout::default(),
                wrap_width: None,
                dirty: true,
                seen: false,
            });
            item.seen = true;
        }
        self.nodes.retain(|_, item| {
            if std::mem::take(&mut item.seen) {
                item.children.clear();
                true
            } else {
                self.tree.remove(item.taffy).unwrap();
                false
            }
        });

        // Detach moved nodes first: attaching in preorder alone could temporarily create
        // a cycle when a node moves above one of its former ancestors.
        for node in &scene.nodes {
            let id = self.nodes[&node.id].taffy;
            let parent = node.parent.map(|index| scene.nodes[index].id);
            if let Some(old) = self.tree.parent(id)
                && Some(old) != parent.map(|parent| self.nodes[&parent].taffy)
            {
                self.tree.remove_child(old, id).unwrap();
            }
            if let Some(parent) = parent {
                self.nodes.get_mut(&parent).unwrap().children.push(id);
            }
        }
        for node in &scene.nodes {
            let item = &self.nodes[&node.id];
            let id = item.taffy;
            if self.tree.child_count(id) != item.children.len()
                || item
                    .children
                    .iter()
                    .enumerate()
                    .any(|(index, &child)| self.tree.child_at_index(id, index).unwrap() != child)
            {
                self.tree.set_children(id, &item.children).unwrap();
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
        let resized = self.viewport.is_none_or(|(old, _)| old != size);
        if self.structure_dirty || self.viewport.is_none() {
            self.sync_tree(scene);
            self.structure_dirty = false;
        }
        if rescale {
            if let Some((_, old_scale)) = self.viewport {
                self.scroll *= scale / old_scale;
            }
            if let Some(preedit) = self.preedit.as_mut() {
                preedit.dirty = true;
            }
        }
        self.viewport = Some((size, scale));
        self.bounds = Rect::new(0.0, 0.0, f64::from(size.0), f64::from(size.1));
        self.layout_dirty = false;

        for (index, node) in scene.nodes.iter().enumerate() {
            let item = self.nodes.get_mut(&node.id).unwrap();
            if !item.dirty && !rescale && item.kind == Some(node.kind) && !(index == 0 && resized) {
                continue;
            }
            item.dirty = false;
            item.kind = Some(node.kind);
            let style = node.style;
            let width = style.width.map(|value| value * zoom);
            let height = style.height.map(|value| value * zoom);
            let padding = style.padding * zoom;
            let container = matches!(node.kind, Kind::Column | Kind::Row);
            let mut flex = FlexStyle {
                display: Display::Flex,
                align_items: if style.start && node.kind == Kind::Column {
                    AlignItems::START
                } else if index == 0 {
                    AlignItems::SAFE_CENTER
                } else {
                    AlignItems::CENTER
                },
                justify_content: if style.start && container {
                    JustifyContent::START
                } else if index == 0 {
                    JustifyContent::SAFE_CENTER
                } else {
                    JustifyContent::CENTER
                },
                flex_shrink: 0.0,
                ..FlexStyle::default()
            };
            if container {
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
                item.wrap_width = if node.kind == Kind::Input {
                    None
                } else {
                    width.map(|value| (value - 2.0 * padding).max(0.0))
                };
                let text = if shows_placeholder(node) {
                    &node.placeholder
                } else {
                    &node.text
                };
                shape_label(
                    &mut self.text,
                    &mut self.fonts,
                    &mut item.label,
                    text,
                    style,
                    zoom,
                    item.wrap_width,
                    None,
                );
                flex.size = Size {
                    width: length(width.unwrap_or_else(|| {
                        let advance = if node.kind == Kind::Input {
                            item.label.full_width() + zoom
                        } else {
                            item.label.width()
                        };
                        advance + 2.0 * padding
                    })),
                    height: length(height.unwrap_or_else(|| item.label.height() + 2.0 * padding)),
                };
            }
            self.tree.set_style(item.taffy, flex).unwrap();
        }
        self.tree
            .compute_layout(
                self.nodes[&scene.nodes[0].id].taffy,
                viewport.map(AvailableSpace::Definite),
            )
            .unwrap();

        self.hits.clear();
        let mut content_bottom: f64 = 0.0;
        for node in &scene.nodes {
            let layout = self.tree.layout(self.nodes[&node.id].taffy).unwrap();
            let origin = node.parent.map_or(Point::ORIGIN, |parent| {
                self.nodes[&scene.nodes[parent].id].rect.origin()
            });
            let rect = Rect::from_origin_size(
                origin + Vec2::new(f64::from(layout.location.x), f64::from(layout.location.y)),
                (f64::from(layout.size.width), f64::from(layout.size.height)),
            );
            self.nodes.get_mut(&node.id).unwrap().rect = rect;
            if node.parent.is_some() {
                content_bottom = content_bottom.max(rect.y1);
            }
            if focusable(node) {
                self.hits.push(node.id);
            }
        }
        let padding = f64::from(scene.nodes[0].style.padding) * scale;
        self.max_scroll = (content_bottom + padding - self.bounds.height()).max(0.0);
        self.scroll = self.scroll.min(self.max_scroll);
    }

    pub(crate) fn hit(&self, x: f64, y: f64) -> Option<NodeId> {
        if !self.bounds.contains((x, y)) {
            return None;
        }
        let content = Point::new(x, y + self.scroll);
        self.hits
            .iter()
            .rev()
            .copied()
            .find(|id| self.nodes[id].rect.contains(content))
    }

    pub(crate) fn center(&self, id: NodeId) -> (f64, f64) {
        let center = self.on_screen(self.nodes[&id].rect).center();
        (center.x, center.y)
    }
}

pub(super) fn focusable(node: &Node) -> bool {
    node.click.is_some() || (node.kind == Kind::Input && node.input.is_some())
}

fn shows_placeholder(node: &Node) -> bool {
    node.kind == Kind::Input && node.text.is_empty() && !node.placeholder.is_empty()
}

fn shape_label(
    text: &mut LayoutContext<()>,
    fonts: &mut FontContext,
    label: &mut Layout<()>,
    value: &str,
    style: Style,
    scale: f32,
    wrap_width: Option<f32>,
    preedit_start: Option<usize>,
) {
    let mut builder = text.ranged_builder(fonts, value, scale, true);
    if let Some(font_size) = style.size {
        builder.push_default(StyleProperty::FontSize(font_size));
    }
    if let Some(start) = preedit_start {
        builder.push(StyleProperty::Underline(true), start..value.len());
    }
    builder.build_into(label, value);
    label.set_alignment(
        if style.start {
            Alignment::Left
        } else {
            Alignment::Center
        },
        AlignmentOptions {
            align_when_overflowing: true,
            ..AlignmentOptions::default()
        },
    );
    label.break_all_lines(wrap_width);
}

fn paint_label(
    target: &mut impl PaintScene,
    item: &PaintedNode,
    rect: Rect,
    style: Style,
    scale: f64,
    ink: Color,
) {
    let label = &item.label;
    let width = f64::from(item.wrap_width.unwrap_or_else(|| label.width()));
    let height = f64::from(label.height());
    let center = rect.center();
    let x = if style.start {
        rect.x0 + f64::from(style.padding) * scale
    } else {
        center.x - width / 2.0
    };
    let origin = Affine::translate((x, center.y - height / 2.0));
    let clip = x + f64::from(label.width()) > rect.x1 || height > rect.height();
    if clip {
        target.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &rect);
    }
    draw_label(target, label, origin, ink);
    if clip {
        target.pop_layer();
    }
}

fn paint_input(
    target: &mut impl PaintScene,
    label: &Layout<()>,
    rect: Rect,
    style: Style,
    scale: f64,
    cursor: Option<(usize, bool)>,
    ink: Color,
    hint_ink: Option<Color>,
) {
    let padding = f64::from(style.padding) * scale;
    let content = rect.inflate(-padding, 0.0);
    if content.width() <= 0.0 {
        return;
    }
    let height = f64::from(label.height());
    let width = f64::from(label.full_width());
    let caret = cursor.map(|(index, _)| {
        let caret_width = scale.max(1.0);
        // The hint is only paint: none of its clusters are editable caret positions.
        if hint_ink.is_none() {
            let caret = Cursor::from_byte_index(label, index, Affinity::Upstream)
                .geometry(label, caret_width as f32);
            if caret.y0 != caret.y1 {
                return Rect::new(caret.x0, caret.y0, caret.x1, caret.y1);
            }
        }
        let caret_height = f64::from(style.size.unwrap_or(16.0)) * scale;
        Rect::new(
            0.0,
            (height - caret_height) / 2.0,
            caret_width,
            (height + caret_height) / 2.0,
        )
    });
    let mut x = if style.start {
        content.x0
    } else {
        content.x0 + ((content.width() - width) / 2.0).max(0.0)
    };
    if let Some(caret) = caret {
        if x + caret.x0 < content.x0 {
            x = content.x0 - caret.x0;
        } else if x + caret.x1 > content.x1 {
            x = content.x1 - caret.x1;
        }
    }
    let offset = Vec2::new(x, rect.center().y - height / 2.0);

    target.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &content);
    draw_label(
        target,
        label,
        Affine::translate(offset),
        hint_ink.unwrap_or(ink),
    );
    if let Some(caret) = caret.filter(|_| cursor.is_some_and(|(_, visible)| visible)) {
        target.fill(
            Fill::NonZero,
            Affine::IDENTITY,
            ink,
            None,
            &(caret + offset),
            AA,
        );
    }
    target.pop_layer();
}

fn draw_label(target: &mut impl PaintScene, label: &Layout<()>, origin: Affine, ink: Color) {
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
                if glyphs.style().underline.is_some() {
                    let x0 = f64::from(glyphs.offset());
                    let y = f64::from(glyphs.baseline() + run.font_size() * 0.1);
                    let underline = Line::new((x0, y), (x0 + f64::from(glyphs.advance()), y));
                    target.stroke(
                        &Stroke::new(f64::from(run.font_size() * 0.06).max(1.0)),
                        origin,
                        ink,
                        None,
                        &underline,
                        AA,
                    );
                }
            }
        }
    }
}

fn contrast_ink(surface: Color) -> Color {
    if surface.split().0.relative_luminance() > 0.179 {
        Color::BLACK
    } else {
        Color::WHITE
    }
}

fn placeholder_ink(surface: Color) -> Color {
    let muted = Color::from_rgb8(0x60, 0x71, 0x6c);
    let background = surface.split().0.relative_luminance();
    let foreground = muted.split().0.relative_luminance();
    if background.max(foreground) + 0.05 >= 4.5 * (background.min(foreground) + 0.05) {
        muted
    } else {
        contrast_ink(surface)
    }
}

#[cfg(test)]
mod tests {
    use ui_vm::Value;

    use super::{Kind, Node, Painter, Scene, Style};
    use crate::app::Identity;

    #[test]
    fn wheel_and_hit_use_the_reordered_content_and_clamp_after_unmount() {
        let node = |id, kind, parent| Node {
            id,
            identity: Identity::Root,
            parent,
            kind,
            style: Style {
                bg: None,
                hover_bg: None,
                color: None,
                size: None,
                padding: 0.0,
                gap: 0.0,
                radius: 0.0,
                width: Some(40.0),
                height: Some(24.0),
                start: true,
            },
            text: String::new(),
            placeholder: String::new(),
            click: (kind == Kind::Button).then_some(Value::Int(0)),
            input: None,
            render: None,
        };
        let mut scene = Scene {
            nodes: vec![
                node(1, Kind::Column, None),
                node(2, Kind::Button, Some(0)),
                node(3, Kind::Button, Some(0)),
                node(4, Kind::Button, Some(0)),
            ],
            ..Scene::default()
        };
        scene.reindex();
        let mut painter = Painter::default();
        painter.prepare(&scene, (40, 48), 1.0);
        assert_eq!(painter.hit(20.0, 12.0), Some(2));
        let (x, y) = painter.center(4);
        assert_eq!(painter.hit(x, y), None);

        assert!(painter.scroll_by(100.0));
        assert_eq!(painter.hit(20.0, 36.0), Some(4));
        let (x, y) = painter.center(2);
        assert_eq!(painter.hit(x, y), None);

        scene.nodes.swap(1, 3);
        scene.nodes.pop();
        scene.reindex();
        painter.structure_changed();
        painter.prepare(&scene, (40, 48), 1.0);
        assert_eq!(painter.hit(20.0, 12.0), Some(4));
        assert_eq!(painter.hit(20.0, 36.0), Some(3));
        assert!(!painter.scroll_by(100.0));
    }
}
