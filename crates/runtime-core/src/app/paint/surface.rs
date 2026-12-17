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
pub use grid::{CellMetrics, GridFont, GridFontSpec};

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
                Command::Image(r, image) => target.image(t, *r, image),
                Command::Text(list) => {
                    for batch in &list.batches {
                        for item in &list.items[batch.items.clone()] {
                            let PaintItem::GlyphRun(i) = *item else {
                                unreachable!("plain text contains no decorations")
                            };
                            let run = &list.runs[i];
                            target.glyph_run(
                                &run.font,
                                run.font_size,
                                &list.coords[run.coords.clone()],
                                run.embolden,
                                run.color,
                                t * batch.transform,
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
