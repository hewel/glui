use super::{
    BoxShape, Painter, Shaper, content_rect,
    list::{ClipShape, PaintItem, PaintList, Target},
    positive, text,
};
use crate::{
    app::{
        NodeId,
        style::{TextAlign, TextStyle},
    },
    surface::{draw::Command, *},
};

mod grid;
pub use grid::{CellMetrics, GridCluster, GridFont, GridFontSpec, GridStyle, TextFragment};

pub struct TextService<'a> {
    shaper: &'a mut Shaper,
    scale_factor: f32,
}

impl TextService<'_> {
    /// Physical pixels per logical pixel on this surface.
    pub fn scale_factor(&self) -> f32 {
        self.scale_factor
    }

    /// Generation of the font collection used for shaping.
    pub fn font_epoch(&self) -> u64 {
        self.shaper.font_epoch
    }

    pub(crate) fn shape(
        &mut self,
        at: Point,
        value: &str,
        size: f32,
        color: Color,
        mono: bool,
    ) -> (Box<PaintList>, usize, usize) {
        let mut layout = Default::default();
        let font = if mono {
            self.shaper.font("monospace")
        } else {
            None
        };
        // The draw API takes physical pixels, but optical size is logical.
        self.shaper.shape(
            &mut layout,
            value,
            TextStyle {
                size: size / self.scale_factor,
                font,
                align: TextAlign::Start,
                ..Default::default()
            },
            self.scale_factor,
            None,
            &[],
        );
        layout.break_all_lines(None);
        let mut list = Box::<PaintList>::default();
        text::draw_label(&mut *list, &layout, Affine::translate(at.to_vec2()), color);
        let count = list.glyphs.len();
        let bytes = std::mem::size_of::<PaintList>()
            + std::mem::size_of_val(list.glyphs.as_slice())
            + std::mem::size_of_val(list.runs.as_slice())
            + std::mem::size_of_val(list.items.as_slice())
            + std::mem::size_of_val(list.batches.as_slice())
            + list.coords.len() * 2;
        (list, count, bytes)
    }
}
impl Painter {
    pub(in crate::app) fn surface_text(&mut self, scale_factor: f32) -> TextService<'_> {
        TextService {
            shaper: &mut self.shaper,
            scale_factor,
        }
    }
    pub(in crate::app) fn surface_geometry(
        &self,
        id: NodeId,
        occluded: bool,
    ) -> Option<SurfaceGeometry> {
        let (_, scale_factor) = self.viewport?;
        let item = self.nodes.get(&id)?;
        let content = content_rect(item, scale_factor);
        let local_to_window =
            self.world_transform(item) * Affine::translate(content.origin().to_vec2());
        let content_size_px = (
            content.width().round() as u32,
            content.height().round() as u32,
        );
        let visible_clip = item
            .transform
            .transform_rect_bbox(content)
            .intersect(item.clip)
            .intersect(self.bounds);
        let visible = !occluded
            && content_size_px.0 > 0
            && content_size_px.1 > 0
            && positive(visible_clip)
            && local_to_window.determinant() != 0.;
        Some(SurfaceGeometry {
            content_size_px,
            scale_factor,
            local_to_window,
            visible_clip,
            visible,
            size_epoch: 0,
        })
    }
}
#[test]
fn replay_keeps_the_blob_until_pixels_change() -> anyhow::Result<()> {
    use crate::app::input::surface_fixture::{Probe, surface_package};
    let probe = Probe::default();
    let mut session = crate::Session::stage_with_surfaces(
        surface_package(),
        crate::Viewport {
            size: (96, 96),
            scale: 1.,
        },
        probe.catalog(),
    )?;
    session.activate()?;
    let image = |frame: &crate::PreparedFrame<'_>| {
        let mut list = PaintList::default();
        frame.record_into(&mut list);
        list.images.pop().unwrap().1.image.data
    };
    let first = image(&session.prepare_frame()?);
    let retained = image(&session.prepare_frame()?);
    assert_eq!(first.id(), retained.id());
    probe.0.lock().unwrap().ports[0].invalidate();
    let changed = image(&session.prepare_frame()?);
    assert_ne!(changed.id(), first.id());
    assert_ne!(changed.data(), first.data());
    Ok(())
}

#[test]
fn pixel_damage_is_a_hint_only_for_the_matching_surface_revision() {
    use anyrender::{Paint, Scene, recording::RenderCommand};

    let damage = PixelDamage {
        base_revision: 5,
        rect: Rect::new(1., 0., 2., 1.),
    };
    let rgba = [12, 34, 56, 255, 78, 90, 12, 255];
    let pixels = || PixelFrame {
        size: (2, 1),
        stride: 8,
        rgba: rgba.into(),
        alpha: AlphaMode::Straight,
        revision: 7,
        damage: Some(damage),
    };
    for previous in [Some(5), Some(6), None] {
        let accepted = SurfaceFrame::Pixels(pixels())
            .accept(42, 3, (2, 1), previous, MAX_BYTES)
            .unwrap();
        let mut list = PaintList::default();
        accepted.draw.replay(&mut list, Affine::IDENTITY);
        assert_eq!(
            list.images[0].2,
            Some(SurfaceImageMeta {
                generation: 42,
                epoch: 3,
                revision: 7,
                damage: (previous == Some(5)).then_some(damage),
            })
        );
        let mut direct = Scene::default();
        accepted.draw.replay(&mut direct, Affine::IDENTITY);
        let mut lowered = Scene::default();
        list.lower_to(&mut lowered);
        for scene in [direct, lowered] {
            let [RenderCommand::Fill(fill)] = scene.commands.as_slice() else {
                panic!("expected one image");
            };
            let Paint::Image(brush) = &fill.brush else {
                panic!("expected an image brush");
            };
            assert_eq!(brush.image.data.data(), rgba);
            assert_eq!(brush.image.data.id(), list.images[0].1.image.data.id());
        }
    }

    let mut builder = SurfaceDraw::builder(8);
    builder.image(damage.rect, pixels()).unwrap();
    let mut list = PaintList::default();
    builder
        .finish()
        .unwrap()
        .replay(&mut list, Affine::IDENTITY);
    assert_eq!(list.images[0].2, None);
}

#[test]
fn retained_text_replays_decorations_with_the_batch_transform() {
    let mut label = Box::<PaintList>::default();
    let local = Affine::translate((3., 4.));
    let line = Line::new((0., 8.), (9., 8.));
    let rect = Rect::new(0., 5., 9., 6.);
    label.line(local, line, 1., Color::WHITE);
    label.rect(local, rect, Color::BLACK);
    let mut draw = SurfaceDraw::builder(1).finish().unwrap();
    draw.commands.push(Command::Text(label));
    let mut output = PaintList::default();
    draw.replay(&mut output, Affine::scale(2.));
    assert_eq!(output.batches[0].transform, Affine::scale(2.) * local);
    assert!(matches!(output.items.as_slice(),
        [PaintItem::Line(l, 1., c), PaintItem::Rect(r, ink)]
        if *l == line && *r == rect && *c == Color::WHITE && *ink == Color::BLACK));
}

impl SurfaceDraw {
    pub(super) fn replay(&self, target: &mut impl Target, t: Affine) {
        for command in &self.commands {
            match command {
                Command::Rect(r, 0., c) => target.rect(t, *r, *c),
                Command::Rect(r, radius, c) => {
                    target.rounded(t, BoxShape::round(r.to_rounded_rect(*radius)), *c)
                }
                Command::Line(line, width, c) => target.line(t, *line, *width, *c),
                Command::Push(r) => target.clip(t, ClipShape::Rect(*r)),
                Command::Pop => target.pop_clip(),
                Command::Image(r, image) => match self.pixel_meta {
                    Some(meta) => target.surface_image(t, *r, image, meta),
                    None => target.image(t, *r, image),
                },
                Command::Fragment(origin, fragment) => {
                    fragment.replay(target, t * Affine::translate(origin.to_vec2()));
                }
                Command::Text(list) => {
                    for batch in &list.batches {
                        let transform = t * batch.transform;
                        for item in &list.items[batch.items.clone()] {
                            let i = match *item {
                                PaintItem::GlyphRun(i) => i,
                                PaintItem::Line(line, width, color) => {
                                    target.line(transform, line, width, color);
                                    continue;
                                }
                                PaintItem::Rect(rect, color) => {
                                    target.rect(transform, rect, color);
                                    continue;
                                }
                                _ => continue,
                            };
                            let run = &list.runs[i];
                            target.glyph_run(
                                &run.font,
                                run.font_size,
                                &list.coords[run.coords.clone()],
                                run.embolden,
                                run.color,
                                transform,
                                run.glyph_transform,
                                list.glyphs[run.glyphs.clone()].iter().copied(),
                            );
                        }
                    }
                }
            }
        }
    }
}
