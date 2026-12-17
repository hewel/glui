use super::*;
use crate::{
    PaintList, Session, Viewport,
    app::{
        input::surface_fixture::{Probe, surface_package},
        paint::{Painter, list::PaintItem},
    },
    resources::ProjectResources,
    surface::{
        Affine, Color, FrameLimit, MAX_GLYPHS, Point, PrepareError, SurfaceDraw, draw::Command,
    },
};
use std::sync::Mutex;

const GRID: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../examples/priv/assets/glui-grid.ttf"
));

#[test]
fn ordered_families_measure_the_same_face_as_an_explicit_asset() {
    let resources = ProjectResources::empty();
    resources.replace([("grid.ttf".into(), GRID.to_vec())].into(), None);
    let mut painter = Painter::new(resources);
    painter.register_fonts([peniko::Blob::new(Arc::new(GRID))]);
    for scale in [1., 2.] {
        let mut text = painter.surface_text(scale);
        let spec = GridFontSpec {
            families: &["NonExistentFont123", " Glui Grid ", "monospace"],
            size: 25.,
            line_height: 1.,
        };
        let font = text.resolve_grid(spec).unwrap();
        assert!(font.is_current(&text));
        assert_eq!(font.logical_size(), 25.);
        assert_eq!(font.scale_factor(), scale);
        let m = font.metrics();
        // The fixture's zero advances 640 units per 1000 em, with 850 ascent.
        assert_eq!(m.width_px, 16. * scale);
        assert_eq!(m.height_px, 25. * scale);
        assert_eq!(m.baseline_px, (21.25 * scale).round());
        for (center, thickness) in [
            (m.underline_y_px, m.underline_width_px),
            (m.strike_y_px, m.strike_width_px),
        ] {
            assert!(thickness >= 1. && thickness.fract() == 0.);
            assert_eq!((center - thickness * 0.5).fract(), 0.);
            assert!((0.0..=m.height_px).contains(&center));
        }
        assert!(m.underline_y_px >= m.baseline_px && m.strike_y_px <= m.underline_y_px);
        let asset = text
            .resolve_grid(GridFontSpec {
                families: &["asset:missing.ttf", "asset:grid.ttf"],
                ..spec
            })
            .unwrap();
        assert_eq!(asset.metrics(), m);
        let tall = text
            .resolve_grid(GridFontSpec {
                line_height: 1.4,
                ..spec
            })
            .unwrap()
            .metrics();
        assert_eq!(tall.width_px, m.width_px);
        assert_eq!(tall.height_px, 35. * scale);
        assert_eq!(tall.baseline_px, m.baseline_px + 5. * scale);
    }
}

#[test]
fn surface_cache_observes_registration_and_viewport_scale() -> anyhow::Result<()> {
    let probe = Probe::default();
    let observations = Arc::new(Mutex::new(Vec::new()));
    let seen = observations.clone();
    let mut cached: Option<GridFont> = None;
    probe.0.lock().unwrap().observe_text = Some(Box::new(move |text| {
        let current = cached.as_ref().is_some_and(|grid| grid.is_current(text));
        let grid = text
            .resolve_grid(GridFontSpec {
                families: &["Glui Grid"],
                size: 25.,
                ..Default::default()
            })
            .unwrap();
        seen.lock()
            .unwrap()
            .push((current, grid.font_epoch(), grid.metrics()));
        cached = Some(grid);
    }));
    let viewport = Viewport {
        size: (192, 192),
        scale: 1.,
    };
    let mut session = Session::stage_with_surfaces(surface_package(), viewport, probe.catalog())?;
    session.activate()?;
    session.prepare_frame()?;
    assert_eq!(
        session.register_fonts([peniko::Blob::new(Arc::new(GRID))]),
        1
    );
    session.prepare_frame()?;
    session.set_viewport(Viewport {
        scale: 2.,
        ..viewport
    })?;
    session.prepare_frame()?;
    let seen = observations.lock().unwrap();
    let [
        (_, initial, _),
        (false, registered, single),
        (false, scaled, double),
    ] = seen.as_slice()
    else {
        panic!("unexpected grid cache observations: {seen:?}");
    };
    assert!(registered > initial);
    assert_eq!(registered, scaled);
    assert_eq!((single.width_px, double.width_px), (16., 32.));
    Ok(())
}

fn cluster(column: u32, text: &str) -> GridCluster<'_> {
    GridCluster {
        column,
        cells: 1.try_into().unwrap(),
        text,
        style: GridStyle::new(Color::WHITE),
    }
}

fn fixture(painter: &mut Painter) -> (TextService<'_>, GridFont) {
    painter.register_fonts([peniko::Blob::new(Arc::new(GRID))]);
    let mut text = painter.surface_text(1.);
    let font = text
        .resolve_grid(GridFontSpec {
            families: &["Glui Grid"],
            ..Default::default()
        })
        .unwrap();
    (text, font)
}

fn replay(row: &TextFragment) -> PaintList {
    let mut draw = SurfaceDraw::builder(1);
    draw.fragment(Point::ZERO, row).unwrap();
    let mut list = PaintList::default();
    draw.finish().unwrap().replay(&mut list, Affine::IDENTITY);
    list
}

#[test]
fn grid_positions_are_independent_of_advance_direction_and_face() {
    let mut painter = Painter::default();
    let (mut text, font) = fixture(&mut painter);
    let m = font.metrics();
    let mut cells = [
        cluster(0, "A"),
        cluster(1, "界"),
        cluster(3, "B"),
        cluster(4, "א"),
        cluster(5, "e\u{301}"),
    ];
    cells[1].cells = 2.try_into().unwrap();
    cells[0].style.weight = 700;
    cells[2].style.italic = true;
    let row = text.grid_line(&font, &cells).unwrap();
    let list = replay(&row);
    for (glyph, col) in list.glyphs[..4].iter().zip([0., 1., 3., 4.]) {
        assert_eq!((glyph.x, glyph.y), (col * m.width_px, m.baseline_px));
    }
    let isolated = replay(&text.grid_line(&font, &[cluster(0, "e\u{301}")]).unwrap());
    assert!(!isolated.glyphs.is_empty());
    assert_eq!(list.glyphs.len(), 4 + isolated.glyphs.len());
    for (g, local) in list.glyphs[4..].iter().zip(&isolated.glyphs) {
        assert_eq!(
            (g.id, g.x, g.y),
            (local.id, 5. * m.width_px + local.x, local.y)
        );
    }
}

#[test]
fn grid_coalesces_runs_and_square_ended_bars_across_blank_cells() {
    let mut painter = Painter::default();
    let (mut text, font) = fixture(&mut painter);
    let m = font.metrics();
    let mut cells = [
        cluster(0, "f"),
        cluster(1, "i"),
        cluster(2, " "),
        cluster(3, ""),
    ];
    for cell in &mut cells {
        cell.style.underline = true;
        cell.style.strikethrough = true;
    }
    cells[3].cells = 2.try_into().unwrap();
    let row = text.grid_line(&font, &cells).unwrap();
    let list = replay(&row);
    assert_eq!(list.glyphs.len(), 2);
    assert_eq!(list.glyphs[1].x, m.width_px);
    assert_eq!(list.runs.len(), 1);
    assert_eq!(list.items.len(), 3);
    for (item, (center, width)) in list.items[1..].iter().zip([
        (m.underline_y_px, m.underline_width_px),
        (m.strike_y_px, m.strike_width_px),
    ]) {
        let PaintItem::Rect(rect, _) = item else {
            panic!("expected decoration bar")
        };
        assert_eq!((rect.x0, rect.x1), (0., 5. * f64::from(m.width_px)));
        assert_eq!(rect.y0, f64::from(center - width * 0.5));
        assert_eq!(rect.height(), f64::from(width));
    }
}

#[test]
fn shared_row_charges_storage_once_but_glyphs_per_placement() {
    let mut painter = Painter::default();
    let (mut text, font) = fixture(&mut painter);
    let value = "0".repeat(512);
    let row = text.grid_line(&font, &[cluster(0, &value)]).unwrap();
    assert_eq!(row.glyph_count(), 512);
    let mut draw = SurfaceDraw::builder(1);
    assert!(matches!(
        draw.fragment(Point::new(f64::NAN, 0.), &row),
        Err(PrepareError::Fatal(HostError::InvalidRequest(_)))
    ));
    let origins = [Point::new(2., 3.), Point::new(4., 27.)];
    for origin in origins {
        draw.fragment(origin, &row.clone()).unwrap();
    }
    assert_eq!(draw.bytes_used(), row.bytes() + 2 * size_of::<Command>());
    assert_eq!(draw.glyphs_used(), 1024);
    let mut list = PaintList::default();
    draw.finish().unwrap().replay(&mut list, Affine::scale(2.));
    assert_eq!(list.batches.len(), 2);
    for (batch, origin) in list.batches.iter().zip(origins) {
        assert_eq!(batch.transform * Point::ZERO, Affine::scale(2.) * origin);
    }

    let mut draw = SurfaceDraw::builder(2);
    for _ in 0..MAX_GLYPHS / row.glyph_count() {
        draw.fragment(Point::ZERO, &row).unwrap();
    }
    assert_eq!(draw.remaining_glyphs(), 0);
    assert_eq!(
        draw.fragment(Point::ZERO, &row),
        Err(FrameLimit::Glyphs.into())
    );
}

#[test]
fn grid_rejects_invalid_input_and_stale_fonts() {
    let mut painter = Painter::default();
    let (mut text, font) = fixture(&mut painter);
    let row = text.grid_line(&font, &[]).unwrap();
    assert!(row.is_current(&text));
    let mut invalid = [
        cluster(0, "\n"),
        cluster(0, "\r"),
        cluster(0, " "),
        cluster(0, ""),
        cluster(0, "a"),
    ];
    invalid[2].style.weight = 0;
    invalid[3].style.weight = 1001;
    invalid[4].style.foreground.components[0] = f32::NAN;
    for cell in invalid {
        assert!(matches!(
            text.grid_line(&font, &[cell]),
            Err(PrepareError::Fatal(HostError::InvalidRequest(_)))
        ));
    }
    let spaces = " ".repeat(MAX_GLYPHS);
    assert!(matches!(
        text.grid_line(&font, &[cluster(0, &spaces), cluster(1, "é")]),
        Err(PrepareError::Limit(FrameLimit::Glyphs))
    ));
    let stale = |mut service: TextService<'_>| {
        assert!(!row.is_current(&service));
        assert!(matches!(service.grid_line(&font, &[]),
            Err(PrepareError::Fatal(HostError::InvalidRequest(reason))) if reason == "stale grid font"));
    };
    stale(painter.surface_text(2.));
    painter.register_fonts([peniko::Blob::new(Arc::new(GRID))]);
    stale(painter.surface_text(1.));
}

#[test]
fn validate_grid_inputs_before_shaping() {
    let mut painter = Painter::default();
    let invalid = |result| assert!(matches!(result, Err(HostError::InvalidRequest(_))));
    for scale in [0., -1., f32::NAN, f32::INFINITY] {
        invalid(painter.surface_text(scale).resolve_grid(Default::default()));
    }
    let mut text = painter.surface_text(1.);
    let spec = GridFontSpec::default();
    for size in [f32::NAN, f32::INFINITY, 0.49, 1024.1] {
        invalid(text.resolve_grid(GridFontSpec { size, ..spec }));
    }
    for line_height in [f32::NAN, f32::INFINITY, 0.49, 8.1] {
        invalid(text.resolve_grid(GridFontSpec {
            line_height,
            ..spec
        }));
    }
    for name in ["", "  ", "a\0b", "a\n", &"é".repeat(129)] {
        invalid(text.resolve_grid(GridFontSpec {
            families: &[name],
            ..spec
        }));
    }
    invalid(text.resolve_grid(GridFontSpec {
        families: &["mono"; 65],
        ..spec
    }));
    assert_eq!(
        text.resolve_grid(GridFontSpec {
            families: &[],
            ..spec
        }),
        text.resolve_grid(spec)
    );
    let name = "é".repeat(128);
    for (size, line_height) in [(0.5, 0.5), (1024., 8.)] {
        let m = text
            .resolve_grid(GridFontSpec {
                families: &[name.as_str(); 64],
                size,
                line_height,
            })
            .unwrap()
            .metrics();
        assert!(m.width_px >= 1. && m.height_px >= 1. && m.baseline_px <= m.height_px);
    }
}
