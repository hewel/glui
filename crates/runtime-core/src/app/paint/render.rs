use anyrender::PaintScene;
use peniko::Fill;

use super::list::{ClipShape, MotionHint, PaintList, Target};

use super::text::{draw_label, draw_selection};
use super::{
    Affine, Asset, Color, Kind, Layout, Node, NodeId, PaintFragment, PaintedNode, Painter, Rect,
    Resolved, Scene, content_rect, contrast, contrast_ink, decorations, positive,
};
use crate::app::style::{TextAlign, TextStyle, TextWrap};

impl Painter {
    pub(crate) fn debug_text(
        &mut self,
        target: &mut impl PaintScene,
        text: &str,
        rect: Rect,
        scale: f64,
        ink: Color,
    ) {
        let mut layout = Layout::default();
        self.shaper.shape(
            &mut layout,
            text,
            TextStyle {
                size: 13.0,
                align: TextAlign::Left,
                wrap: TextWrap::Wrap,
                ..TextStyle::default()
            },
            scale as f32,
            None,
            &[],
        );
        layout.break_all_lines(Some(rect.width() as f32));
        target.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &rect);
        draw_label(
            target,
            &layout,
            Affine::translate(rect.origin().to_vec2()),
            ink,
        );
        target.pop_clip();
    }

    pub fn paint(
        &mut self,
        scene: &Scene,
        target: &mut impl PaintScene,
        size: (u32, u32),
        scale: f64,
        hovered: Option<NodeId>,
        focused: Option<NodeId>,
        pressed: Option<NodeId>,
    ) {
        self.emit(scene, target, size, scale, hovered, focused, pressed);
    }

    pub fn paint_list(
        &mut self,
        scene: &Scene,
        list: &mut PaintList,
        size: (u32, u32),
        scale: f64,
        hovered: Option<NodeId>,
        focused: Option<NodeId>,
        pressed: Option<NodeId>,
    ) {
        list.clear();
        self.emit(scene, list, size, scale, hovered, focused, pressed);
    }

    fn opacity_bounds(&self, item: &PaintedNode, scale: f64) -> Rect {
        // subtree_bounds already includes this node's local transform. Portals
        // have their own placement base rather than their parent's scroll base.
        let base = if item.anchor_attr.is_some() {
            let Some(inv) = super::layout::try_inverse(self.local_transform(item, scale)) else {
                return Rect::ZERO;
            };
            item.transform * inv
        } else if let Some(parent) = item.parent {
            let parent = &self.nodes[&parent];
            self.world_transform(parent) * Affine::translate(-parent.scroll)
        } else {
            Affine::IDENTITY
        };
        base.transform_rect_bbox(item.subtree_bounds.get())
            .inflate(1., 1.)
            .intersect(item.clip)
            .intersect(self.bounds)
    }

    pub(super) fn motion_hint(&self, mut id: NodeId) -> MotionHint {
        if !self.animations.has_presentation() {
            return MotionHint::Static;
        }
        // Paint order can raise popups past siblings. Follow the transform
        // ancestry rather than assuming the preceding batch is the parent.
        let mut motion = MotionHint::Static;
        loop {
            motion = motion.max(self.animations.local_motion(id));
            let item = &self.nodes[&id];
            if motion == MotionHint::GeneralTransform || item.anchor_attr.is_some() {
                break;
            }
            let Some(parent) = item.parent else { break };
            id = parent;
        }
        motion
    }

    fn effective_ink(&self, item: &PaintedNode) -> Color {
        if self.animations.has_presentation() {
            let mut cursor = item;
            loop {
                if let Some(ink) = self.presented(cursor).ink_override() {
                    return ink;
                }
                if cursor.style.local_ink {
                    break;
                }
                let Some(parent) = cursor.parent else { break };
                cursor = &self.nodes[&parent];
            }
        }
        item.style
            .ink
            .unwrap_or_else(|| contrast_ink(item.style.surface()))
    }

    fn emit(
        &mut self,
        scene: &Scene,
        target: &mut impl Target,
        size: (u32, u32),
        scale: f64,
        hovered: Option<NodeId>,
        focused: Option<NodeId>,
        pressed: Option<NodeId>,
    ) {
        self.set_hover(hovered);
        self.set_focus(focused);
        self.interaction.active = pressed;
        self.prepare(scene, size, scale);
        let canvas = self
            .order
            .first()
            .and_then(|id| self.nodes[id].style.canvas);
        let transparent = scene
            .nodes
            .first()
            .is_some_and(|root| root.attrs.transparent);
        target.background(
            self.bounds,
            canvas.or((!transparent).then_some(Color::WHITE)),
        );
        let mut layers = std::mem::take(&mut self.layers);
        // The render target already clips to the viewport, including damage
        // patches, which only cover a subrectangle of it.
        for &entry in &self.visible {
            let item = self.nodes.get_slot(entry.slot, entry.id);
            let node = &scene.nodes[item.index];
            // A raised popup may follow a deeper sibling's open paint layers.
            while layers.last().is_some_and(|(depth, ancestor)| {
                item.anchor_attr.is_some()
                    || Some(item.index) == self.modal
                    || *depth >= item.depth
                    || (item.popup && self.nodes[ancestor].index > item.index)
            }) {
                self.finish_node(layers.pop().unwrap().1, target, scale);
            }
            target.node(Some(node.id), self);
            let opacity = self.presented(item).opacity();
            if let Some(opacity) = opacity {
                target.opacity(opacity, self.opacity_bounds(item, scale));
            }
            let motion_clip = self.motion_clip(item);
            if let Some(rect) = motion_clip {
                target.clip(item.transform, ClipShape::Rect(rect));
            }
            let ink = if item.paint_bounds.get() == item.rect {
                item.visual_rect
            } else {
                item.transform.transform_rect_bbox(item.paint_bounds.get())
            };
            if positive(item.clip.intersect(ink)) {
                self.paint_layer(node, item, target, scale, item.transform);
            }
            let clip = item.needs_child_clip(scale);
            if clip {
                // A zero-radius RoundedRect still forces an isolated path layer
                // in Vello CPU, including for the full-window root clip.
                // Keep isolation for antialiased edges shared by several draws.
                let shape = item.style.box_shape(item.rect, scale);
                if shape.is_rect()
                    && item.visual_rect == item.visual_rect.round()
                    && item.transform.as_coeffs()[1] == 0.
                    && item.transform.as_coeffs()[2] == 0.
                {
                    target.clip(item.transform, ClipShape::Rect(item.rect));
                } else {
                    target.clip(item.transform, ClipShape::RoundedRect(shape));
                }
            }
            if clip
                || motion_clip.is_some()
                || item.has_scrollbars()
                || opacity.is_some()
                || item.style.has_inner_border()
                || item.style.ring.is_some()
                || (self.interaction.focus_visible && self.interaction.focused == Some(entry.id))
            {
                layers.push((item.depth, entry.id));
            }
        }
        while let Some((_, id)) = layers.pop() {
            self.finish_node(id, target, scale);
        }
        self.layers = layers;
        if let Some(ghost) = self.drag_ghost
            && self.nodes.contains_key(&ghost.source)
        {
            let origin = (ghost.position - ghost.origin * scale).round();
            target.node(Some(ghost.source), self);
            target.opacity(0.85, self.bounds);
            self.paint_preview(
                scene,
                ghost.source,
                target,
                scale,
                Affine::translate(origin.to_vec2()),
            );
            target.pop_opacity();
        }
        target.node(None, self);
        self.paint_diagnostic(target, scale);
    }

    // Culled rows have no current world transform. Walk local geometry instead,
    // starting a fresh clip chain at the source and excluding detached popups.
    fn paint_preview(
        &mut self,
        scene: &Scene,
        id: NodeId,
        target: &mut impl Target,
        scale: f64,
        transform: Affine,
    ) {
        let item = self.nodes.get_mut(&id).unwrap();
        item.fit_label(&mut self.shaper, scale);
        let item = &self.nodes[&id];
        let node = &scene.nodes[item.index];
        target.node(Some(id), self);
        if let Some(opacity) = self.presented(item).opacity() {
            target.opacity(opacity, self.bounds);
        }
        if let Some(rect) = self.motion_clip(item) {
            target.clip(transform, ClipShape::Rect(rect));
        }
        self.paint_layer(node, item, target, scale, transform);
        let clipped = item.clips && item.child_len != 0;
        let shape = item.style.box_shape(item.rect, scale);
        if clipped {
            target.clip(transform, ClipShape::RoundedRect(shape));
        }
        let base = transform * Affine::translate(-item.scroll);
        let mut index = item.index + 1;
        let end = item.subtree_end;
        while index < end {
            let child_id = self.order[index];
            let child = &self.nodes[&child_id];
            let next = child.subtree_end;
            if child.anchor_attr.is_none()
                && Some(index) != self.modal
                && positive(
                    base.transform_rect_bbox(child.subtree_bounds.get())
                        .intersect(self.bounds),
                )
            {
                self.paint_preview(
                    scene,
                    child_id,
                    target,
                    scale,
                    base * self.local_transform(child, scale),
                );
            }
            index = next;
        }
        self.finish_layer(node.id, target, scale, transform, clipped, shape);
    }

    fn paint_layer(
        &self,
        node: &Node,
        item: &PaintedNode,
        target: &mut impl Target,
        scale: f64,
        transform: Affine,
    ) {
        // TextBlock caches its own glyphs. Recording its rectangular content
        // clip as a path would force an isolated layer on CPU replay.
        let cached = !matches!(node.kind, Kind::Input | Kind::Surface)
            && item.label.is_none()
            && (item.asset.is_some()
                || !node.attrs.canvas.is_empty()
                || !item.style.shadows.is_empty()
                || item.style.gradient.is_some()
                || item.style.border != [0.0; 4]
                || self.presented(item).opacity().is_some())
            && !(item.asset.is_some()
                && self.animations.has_presentation()
                && !item.style.local_ink);
        if !cached {
            self.paint_node(node, item, target, scale, transform);
            return;
        }
        target.cached_node(self, node, item, scale, transform);
    }

    pub(super) fn paint_cached(
        &self,
        node: &Node,
        item: &PaintedNode,
        target: &mut impl PaintScene,
        scale: f64,
        transform: Affine,
    ) {
        let active = self.interaction.active == Some(node.id);
        let mut layer = item.fragment.borrow_mut();
        // A higher-resolution SVG replaces its pixels, not its layout.
        let revision = item.asset.as_ref().map_or(0, |slot| slot.revision.get());
        let (old_active, old_revision, fragment) =
            layer.get_or_insert_with(|| (active, revision, PaintFragment::new()));
        if *old_active != active || *old_revision != revision || fragment.commands.is_empty() {
            *old_active = active;
            *old_revision = revision;
            fragment.reset();
            self.paint_node(node, item, fragment, scale, Affine::IDENTITY);
        }
        fragment.replay(target, transform);
    }

    pub(super) fn paint_node(
        &self,
        node: &Node,
        item: &PaintedNode,
        target: &mut impl Target,
        scale: f64,
        transform: Affine,
    ) {
        let style = &item.style;
        let shape = style.box_shape(item.rect, scale);
        let ink = || self.effective_ink(item);
        let pressed = self.interaction.active == Some(node.id)
            && !item.blocked
            && !style.active_rule
            && node.press_overlay();
        decorations::paint_box(
            target,
            shape,
            self.presented(item),
            transform,
            scale,
            pressed,
        );
        let content = content_rect(item, scale);
        if positive(content) {
            if let Some(descriptor) = node.attrs.surface()
                && let Some(frame) = descriptor.frame.borrow().as_ref()
            {
                target.clip(transform, ClipShape::RoundedRect(shape));
                target.clip(transform, ClipShape::Rect(content));
                frame.draw.replay(
                    target,
                    transform * Affine::translate(content.origin().to_vec2()),
                );
                target.pop_clip();
                target.pop_clip();
            }
            if !node.attrs.canvas.is_empty() {
                target.clip(transform, ClipShape::RoundedRect(shape));
                target.canvas(&node.attrs.canvas, content, transform, scale);
                target.pop_clip();
            }
            if let Some(slot) = item.asset.as_ref() {
                target.clip(transform, ClipShape::RoundedRect(shape));
                if let Some(asset) = slot.ready() {
                    target.asset(&asset, content, transform, ink(), scale);
                } else if item.label.is_none() {
                    let icon = if slot.completed() { "warning" } else { "image" };
                    let size = (24.0 * scale).min(content.width()).min(content.height());
                    let center = content.center();
                    let icon_rect = Rect::from_center_size(center, (size, size));
                    target.asset(
                        &Asset::Icon(icon),
                        icon_rect,
                        transform,
                        placeholder_ink(style),
                        scale,
                    );
                }
                target.pop_clip();
            }
            if let Some(label) = item.label.realized() {
                let focused = self.interaction.focused == Some(node.id);
                let preedit = self.preedit.as_ref().filter(|p| focused && p.id == node.id);
                let (layout, offset) =
                    preedit.map_or((label.visible(), label.offset), |p| (&p.label, p.offset));
                let origin = transform * Affine::translate(offset);
                target.clip(transform, ClipShape::Rect(content));
                if let Some((anchor, caret)) = self.selection_range(node.id, focused)
                    && preedit.is_none()
                    && !label.placeholder
                {
                    let highlight = style.palette.color("selection").unwrap();
                    draw_selection(
                        target,
                        layout,
                        origin,
                        (label.to_visible(anchor), label.to_visible(caret)),
                        highlight,
                        scale,
                    );
                }
                let ink = if preedit.is_none() && label.placeholder {
                    placeholder_ink(style)
                } else {
                    ink()
                };
                if preedit.is_none() {
                    target.label(label, origin, ink);
                } else {
                    draw_label(target, layout, origin, ink);
                }
                let caret = if focused {
                    match preedit {
                        Some(p) if p.cursor.is_some() => p.caret,
                        Some(_) => None,
                        None => label.caret,
                    }
                } else {
                    None
                };
                if let Some(caret) = caret {
                    target.rect(transform, caret, ink);
                }
                target.pop_clip();
            }
        }
    }

    fn paint_diagnostic(&mut self, target: &mut impl Target, scale: f64) {
        let Some(diagnostic) = &mut self.diagnostic else {
            return;
        };
        let pad = 14.0 * scale;
        if self.bounds.width() <= 2.0 * pad || self.bounds.height() <= 2.0 * pad {
            return;
        }
        if diagnostic.viewport != self.viewport {
            let style = TextStyle {
                size: 14.0,
                align: TextAlign::Left,
                wrap: TextWrap::Wrap,
                ..TextStyle::default()
            };
            self.shaper.shape(
                &mut diagnostic.layout,
                &diagnostic.text,
                style,
                scale as f32,
                None,
                &[],
            );
            diagnostic
                .layout
                .break_all_lines(Some((self.bounds.width() - 2.0 * pad) as f32));
            diagnostic.viewport = self.viewport;
        }
        let height =
            (f64::from(diagnostic.layout.height()) + 2.0 * pad).min(self.bounds.height() * 0.45);
        let panel = Rect::new(
            self.bounds.x0,
            self.bounds.y1 - height,
            self.bounds.x1,
            self.bounds.y1,
        );
        let bg = Color::from_rgb8(42, 25, 27);
        let ink = Color::from_rgb8(255, 228, 222);
        target.rect(Affine::IDENTITY, panel, bg);
        target.rect(
            Affine::IDENTITY,
            Rect::new(panel.x0, panel.y0, panel.x1, panel.y0 + 2.0 * scale),
            Color::from_rgb8(228, 116, 111),
        );
        target.clip(Affine::IDENTITY, ClipShape::Rect(panel));
        draw_label(
            target,
            &diagnostic.layout,
            Affine::translate((panel.x0 + pad, panel.y0 + pad)),
            ink,
        );
        target.pop_clip();
    }
}

fn placeholder_ink(style: &Resolved) -> Color {
    if style.high_contrast {
        return contrast_ink(style.surface());
    }
    let muted = style.palette.color("muted").unwrap();
    if contrast(muted, style.surface()) >= 4.5 {
        muted
    } else {
        contrast_ink(style.surface())
    }
}
