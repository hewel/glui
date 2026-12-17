use super::fixtures::node;

#[test]
fn failed_surface_preparation_retires_input_and_ports() -> anyhow::Result<()> {
    use crate::app::input::surface_fixture::{Probe, surface_package};
    let probe = Probe::default();
    probe.0.lock().unwrap().candidate = Some(|_, _| Err(crate::HostError::NotFound.into()));
    let mut s = crate::Session::stage_with_surfaces(
        surface_package(),
        crate::Viewport {
            size: (96, 96),
            scale: 1.,
        },
        probe.catalog(),
    )?;
    s.activate()?;
    s.prepare_frame()?;
    assert!(
        s.surface_status("panel", "unsaved")
            .unwrap()
            .failure
            .is_some()
    );
    let port = probe.0.lock().unwrap().ports[0].clone();
    assert!(matches!(
        port.emit(vec![1]),
        Err(crate::HostError::NotFound)
    ));
    port.invalidate();
    s.prepare_frame()?;
    assert_eq!(probe.0.lock().unwrap().prepares, 1);
    Ok(())
}
use super::*;
#[test]
fn secondary_painter_tracks_committed_bundle_reloads() -> anyhow::Result<()> {
    use crate::app::{App, effects::Effects, input::editor_package};

    let mut package = editor_package();
    let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><circle cx="8" cy="8" r="6"/></svg>"#;
    package.assets.insert("logo.svg".into(), svg.to_vec());
    let font = include_bytes!("../../../../../examples/priv/assets/glui-grid.ttf");
    package.assets.insert("grid.ttf".into(), font.to_vec());
    let effects = Effects::with_backend(crate::session::Portable::default());
    let mut parent = App::new(package, None, 1, effects, "main", None)?;
    assert_eq!(
        parent.register_fonts([peniko::Blob::new(Arc::new(font.as_slice()))]),
        1
    );
    let host_grid = |painter: &mut Painter| {
        painter
            .surface_text(1.)
            .resolve_grid(crate::GridFontSpec {
                families: &["Glui Grid"],
                size: 25.,
                ..Default::default()
            })
            .unwrap()
    };
    let (mut child, ()) = parent.secondary("child", |app| {
        assert_eq!(app.resources.bytes("logo.svg").unwrap().as_slice(), svg);
        Ok(())
    })?;

    let mut image = node(2, Kind::Column, Some(0), &[("width", 48), ("height", 48)]);
    image.attrs.extra_mut().image = "asset:logo.svg".into();
    let mut scene = Scene {
        nodes: vec![node(1, Kind::Column, None, &[]), image],
        ..Scene::default()
    };
    scene.reindex();
    let resolve = |painter: &mut Painter| {
        painter.prepare(&scene, (200, 200), 1.);
        let deadline = Instant::now() + crate::time::Duration::from_secs(5);
        while painter.asset_deadline().is_some() {
            assert!(Instant::now() < deadline, "SVG decoding timed out");
            painter.poll_assets();
            std::thread::yield_now();
        }
        painter.nodes[&2].asset.as_ref().unwrap().ready().is_some()
    };
    assert!(resolve(&mut child.painter));
    assert!(child.painter.shaper.font("asset:grid.ttf").is_some());
    let cached = host_grid(&mut child.painter);
    assert_eq!(cached.metrics().width_px, 16.);

    let mut image_only = editor_package();
    image_only.assets.insert("grid.ttf".into(), font.to_vec());
    image_only.assets.insert("logo.svg".into(), svg.to_vec());
    image_only.assets.insert("other.png".into(), vec![0]);
    parent.reload(image_only)?;
    assert!(resolve(&mut child.painter));
    assert!(cached.is_current(&child.painter.surface_text(1.)));
    let generation = parent.resources.generation();

    let mut invalid = editor_package();
    invalid.window.width = 0;
    assert!(parent.reload(invalid).is_err());
    assert_eq!(child.resources.generation(), generation);
    assert_eq!(child.resources.bytes("logo.svg").unwrap().as_slice(), svg);

    let mut replacement = editor_package();
    replacement
        .assets
        .insert("logo.svg".into(), b"invalid".to_vec());
    replacement
        .assets
        .insert("grid.ttf".into(), b"invalid".to_vec());
    parent.reload(replacement)?;
    assert_ne!(parent.resources.generation(), generation);
    assert!(!resolve(&mut child.painter));
    assert!(child.painter.shaper.font("asset:grid.ttf").is_none());
    assert!(!cached.is_current(&child.painter.surface_text(1.)));
    assert_eq!(host_grid(&mut child.painter).metrics(), cached.metrics());
    assert_eq!(host_grid(&mut parent.painter).metrics(), cached.metrics());
    let (mut sibling, ()) = parent.secondary("sibling", |_| Ok(()))?;
    assert_eq!(host_grid(&mut sibling.painter).metrics(), cached.metrics());
    Ok(())
}
