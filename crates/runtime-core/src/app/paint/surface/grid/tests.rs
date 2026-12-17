use super::*;
use crate::{
    Session, Viewport,
    app::{
        input::surface_fixture::{Probe, surface_package},
        paint::Painter,
    },
    resources::ProjectResources,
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
