use super::*;
use crate::app::input::surface_fixture::Candidate;
use anyrender::ImageRenderer;
use anyrender_vello_cpu::VelloCpuImageRenderer;

const RECT: Rect = Rect::new(0., 0., 2., 2.);

// Charge each image to the display list without allocating a whole frame's worth of pixels.
fn images(revision: u64, count: usize) -> Result<SurfaceDrawBuilder, PrepareError> {
    let rgba: Arc<[u8]> = vec![0; 1 << 20].into();
    let mut draw = SurfaceDraw::builder(revision);
    for _ in 0..count {
        draw.image(
            RECT,
            PixelFrame {
                size: (512, 512),
                stride: 2048,
                rgba: rgba.clone(),
                alpha: AlphaMode::Straight,
                revision,
                damage: None,
            },
        )?;
    }
    Ok(draw)
}

#[test]
fn decorated_grid_matches_immediate_and_recorded_pixels() -> Result<()> {
    let probe = Probe::default();
    probe.0.lock().unwrap().candidate = Some(|ctx, revision| {
        let font = ctx.text.resolve_grid(GridFontSpec {
            families: &["Glui Grid"],
            ..Default::default()
        })?;
        let mut style = GridStyle::new(Color::WHITE);
        style.weight = 700;
        style.italic = true;
        style.underline = true;
        style.strikethrough = true;
        let row = ctx.text.grid_line(
            &font,
            &[GridCluster {
                column: 0,
                cells: 2.try_into().unwrap(),
                text: "00",
                style,
            }],
        )?;
        let mut draw = SurfaceDraw::builder(revision);
        draw.fragment(Point::new(2., 2.), &row)?;
        draw.fragment(Point::new(2., 22.), &row)?;
        Ok(Some(SurfaceFrame::Draw(draw.finish()?)))
    });
    let mut session = Session::stage_with_surfaces(surface_package(), VIEW, probe.catalog())?;
    let font = include_bytes!("../../../../../../examples/priv/assets/glui-grid.ttf");
    session.register_fonts([peniko::Blob::new(Arc::new(font.as_slice()))]);
    session.activate()?;
    let frame = session.prepare_frame()?;
    let mut list = PaintList::default();
    frame.record_into(&mut list);
    assert!(
        list.items
            .iter()
            .filter(|item| matches!(item, crate::app::paint::list::PaintItem::GlyphRun(_)))
            .count()
            >= 2
    );
    let mut renderer = VelloCpuImageRenderer::new(frame.size.0, frame.size.1);
    let (mut direct, mut recorded) = (Vec::new(), Vec::new());
    renderer.render_to_vec(|scene| frame.paint_into(scene), &mut direct);
    renderer.reset();
    renderer.render_to_vec(|scene| list.lower_to(scene), &mut recorded);
    assert!(direct == recorded);
    Ok(())
}

#[test]
fn rejected_draw_preserves_pixels_capture_focus_and_explicit_retry() -> Result<()> {
    let cases: [(FrameLimit, Candidate); 4] = [
        (FrameLimit::Commands, |ctx, revision| {
            let mut draw = SurfaceDraw::builder(revision);
            for _ in 0..ctx.limits.max_commands {
                draw.fill_rect(RECT, Color::WHITE)?;
            }
            assert_eq!(
                (draw.commands_used(), draw.remaining_commands()),
                (16384, 0)
            );
            draw.fill_rect(RECT, Color::WHITE)?;
            Ok(None)
        }),
        (FrameLimit::Glyphs, |ctx, revision| {
            let mut draw = SurfaceDraw::builder(revision);
            let text = "a".repeat(ctx.limits.max_glyphs + 1);
            assert_eq!(
                (draw.glyphs_used(), draw.remaining_glyphs()),
                (0, MAX_GLYPHS)
            );
            draw.monospace_run(&mut ctx.text, Point::ZERO, &text, 12., Color::WHITE)?;
            Ok(None)
        }),
        (FrameLimit::ClipDepth, |ctx, revision| {
            let mut draw = SurfaceDraw::builder(revision);
            for _ in 0..ctx.limits.max_clip_depth {
                draw.push_clip(RECT)?;
            }
            assert_eq!(draw.clip_depth(), 64);
            draw.push_clip(RECT)?;
            Ok(None)
        }),
        (FrameLimit::FrameBytes, |_, revision| {
            Ok(Some(SurfaceFrame::Draw(images(revision, 64)?.finish()?)))
        }),
    ];
    for (limit, candidate) in cases {
        let (mut s, probe) = start(surface_package())?;
        let (port, transform) = {
            let state = probe.0.lock().unwrap();
            (state.ports[0].clone(), state.geometry[0].local_to_window)
        };
        let inside = transform * Point::new(8., 7.);
        s.handle(mouse_button(
            inside,
            MouseButton::Left,
            ElementState::Pressed,
        ))?;
        let mut renderer = VelloCpuImageRenderer::new(VIEW.size.0, VIEW.size.1);
        let mut paint = |frame: PreparedFrame<'_>| {
            let mut pixels = vec![];
            renderer.reset();
            renderer.render_to_vec(|target| frame.paint_into(target), &mut pixels);
            pixels
        };
        let before = paint(s.prepare_frame()?);
        probe.0.lock().unwrap().candidate = Some(candidate);
        port.invalidate();
        assert!(paint(s.prepare_frame()?) == before);
        let status = s.surface_status("panel", "unsaved").unwrap();
        assert_eq!(status.revision, Some(1));
        assert_eq!(status.failure, None);
        assert_eq!(status.last_rejection, Some(limit));
        assert!(!s.app.surface_due(Instant::now()));
        s.prepare_frame()?;
        assert!(s.handle(key(ElementState::Pressed, false))?.consumed);
        let outside = transform * Point::new(170., 7.);
        s.handle(mouse_button(
            outside,
            MouseButton::Left,
            ElementState::Released,
        ))?;
        {
            let mut state = probe.0.lock().unwrap();
            assert_eq!(state.rejections, [limit]);
            assert_eq!(state.prepares, 2);
            assert_eq!(state.keys, [("c".into(), true, false)]);
            assert!(state.pointers.iter().any(|p| p.action == PointerAction::Up));
            state.candidate = Some(|_, _| Ok(None));
        }
        port.invalidate();
        s.prepare_frame()?;
        assert_eq!(
            s.surface_status("panel", "unsaved").unwrap().last_rejection,
            Some(limit)
        );
        probe.0.lock().unwrap().candidate = None;
        port.invalidate();
        assert!(paint(s.prepare_frame()?) != before);
        let recovered = s.surface_status("panel", "unsaved").unwrap();
        assert_eq!(recovered.generation, status.generation);
        assert_eq!(recovered.revision, Some(4));
        assert_eq!(recovered.last_rejection, None);
    }
    Ok(())
}

#[test]
fn aggregate_budget_credits_replaced_frames_and_rejects_only_the_candidate() -> Result<()> {
    let mut p = surface_package();
    for name in ["second", "third"] {
        let mut site = p.template.subs[0].sites[1].clone();
        if let Content::Fragment { slot, .. } = &mut site.content {
            *slot = p.program.slots.len() as _;
        }
        p.template.subs[0].sites.push(site);
        let mut slot = p.program.slots[0].clone();
        slot.function = p.program.functions.len() as _;
        p.program.slots.push(slot);
        let mut function = p.program.functions[4].clone();
        function.name = name.into();
        function.code.insert(0, Op::Text(0, name.into()));
        p.program.functions.push(function);
    }
    let probe = Probe::default();
    let mut s = Session::stage_with_surfaces(
        p,
        Viewport {
            size: (320, 320),
            scale: 1.,
        },
        probe.catalog(),
    )?;
    s.activate()?;
    s.prepare_frame()?;
    let keys = ["unsaved", "second", "third"];
    let initial = keys.map(|k| s.surface_status("panel", k).unwrap().revision.unwrap());
    let ports = probe.0.lock().unwrap().ports.clone();
    let large = images(1, 63).unwrap();
    let bytes = large.bytes_used();
    assert_eq!(bytes + large.remaining_bytes(), 64 << 20);
    let small = 48 * 48 * 4;
    probe.0.lock().unwrap().candidate =
        Some(|_, revision| Ok(Some(SurfaceFrame::Draw(images(revision, 63)?.finish()?))));
    for port in &ports {
        port.invalidate();
    }
    s.prepare_frame()?;
    let rejected = keys
        .iter()
        .position(|k| {
            s.surface_status("panel", k)
                .unwrap()
                .last_rejection
                .is_some()
        })
        .unwrap();
    let status = s.surface_status("panel", keys[rejected]).unwrap();
    assert_eq!(status.last_rejection, Some(FrameLimit::AggregateBytes));
    assert_eq!(status.failure, None);
    assert_eq!(status.revision, Some(initial[rejected]));
    assert!(!s.app.surface_due(Instant::now()));
    {
        let mut state = probe.0.lock().unwrap();
        assert_eq!(state.rejections, [FrameLimit::AggregateBytes]);
        let available: Vec<_> = state.limits.iter().map(|l| l.available_bytes).collect();
        let total = 128 << 20;
        assert_eq!(
            available,
            [
                total,
                total - small,
                total - 2 * small,
                total - 2 * small,
                total - small - bytes,
                total - 2 * bytes
            ]
        );
        state.candidate = None;
    }
    for port in ports {
        port.invalidate();
    }
    s.prepare_frame()?;
    let recovered = s.surface_status("panel", keys[rejected]).unwrap();
    assert_eq!(recovered.last_rejection, None);
    assert!(recovered.revision > status.revision);
    Ok(())
}

#[test]
fn invalid_candidates_retire_even_after_a_recoverable_rejection() -> Result<()> {
    let cases: [Candidate; 6] = [
        |_, _| Ok(Some(SurfaceFrame::Draw(SurfaceDraw::builder(1).finish()?))),
        |ctx, revision| {
            Ok(Some(SurfaceFrame::Pixels(PixelFrame {
                size: ctx.geometry.content_size_px,
                stride: 0,
                rgba: Arc::from([]),
                alpha: AlphaMode::Straight,
                revision,
                damage: None,
            })))
        },
        |_, rev| {
            SurfaceDraw::builder(rev).fill_rect(Rect::ZERO, Color::WHITE)?;
            Ok(None)
        },
        |_, rev| {
            let mut color = Color::WHITE;
            color.components[0] = f32::NAN;
            SurfaceDraw::builder(rev).fill_rect(RECT, color)?;
            Ok(None)
        },
        |_, rev| {
            let mut draw = SurfaceDraw::builder(rev);
            draw.push_clip(RECT)?;
            Ok(Some(SurfaceFrame::Draw(draw.finish()?)))
        },
        |_, _| Err(PrepareError::Fatal(crate::HostError::NotFound)),
    ];
    for candidate in cases {
        let (mut s, probe) = start(surface_package())?;
        let port = probe.0.lock().unwrap().ports[0].clone();
        probe.0.lock().unwrap().candidate = Some(|_, _| Err(FrameLimit::Commands.into()));
        port.invalidate();
        s.prepare_frame()?;
        probe.0.lock().unwrap().candidate = Some(candidate);
        port.invalidate();
        s.prepare_frame()?;
        let status = s.surface_status("panel", "unsaved").unwrap();
        assert!(status.failure.is_some());
        assert_eq!(status.last_rejection, None);
        assert!(port.pending.lock().unwrap().closed);
        port.invalidate();
        s.prepare_frame()?;
        s.handle(key(ElementState::Pressed, false))?;
        let state = probe.0.lock().unwrap();
        assert_eq!(state.prepares, 3);
        assert!(state.keys.is_empty());
        assert_eq!(state.focus.last(), Some(&false));
    }
    Ok(())
}
