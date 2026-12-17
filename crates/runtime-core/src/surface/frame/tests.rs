use super::*;
use crate::surface::draw::Command;
fn pixels() -> PixelFrame {
    PixelFrame {
        size: (1, 2),
        stride: 5,
        rgba: vec![100, 10, 20, 128, 0, 10, 20, 30, 255, 0].into(),
        alpha: AlphaMode::Straight,
        revision: 1,
        damage: None,
    }
}
#[test]
fn padded_rows_alpha_and_texture_identity() {
    let mut a = pixels();
    let (straight, bytes, _) = pixels()
        .pack(MAX_BYTES, FrameLimit::AggregateBytes)
        .unwrap();
    assert_eq!(bytes, 8);
    assert_eq!(
        straight.image.data.data(),
        [100, 10, 20, 128, 10, 20, 30, 255]
    );
    assert_eq!(straight.image.alpha_type, ImageAlphaType::Alpha);
    a.alpha = AlphaMode::Premultiplied;
    a.revision = 2;
    let accepted = SurfaceFrame::Pixels(a)
        .accept(1, 1, (1, 2), Some(1), 10)
        .unwrap();
    let Command::Image(_, image) = &accepted.draw.commands[0] else {
        panic!()
    };
    assert_eq!(image.image.alpha_type, ImageAlphaType::AlphaPremultiplied);
    assert_ne!(image.image.data.id(), straight.image.data.id());
    assert!(
        SurfaceFrame::Pixels(pixels())
            .accept(1, 1, (1, 2), Some(1), MAX_BYTES)
            .is_err()
    );
}
#[test]
fn malformed_damage_is_fatal() {
    let valid = Rect::new(0., 0., 1., 2.);
    for (base_revision, rect) in [
        (1, valid),
        (2, valid),
        (0, Rect::new(-1., 0., 1., 1.)),
        (0, Rect::new(0., -1., 1., 1.)),
        (0, Rect::new(1., 0., 0., 1.)),
        (0, Rect::new(0., 1., 1., 0.)),
        (0, Rect::new(0., 0., 2., 1.)),
        (0, Rect::new(0., 0., 1., 3.)),
        (0, Rect::new(f64::NAN, 0., 1., 1.)),
    ] {
        let mut frame = pixels();
        frame.damage = Some(PixelDamage {
            base_revision,
            rect,
        });
        assert_eq!(
            frame
                .pack(MAX_BYTES, FrameLimit::AggregateBytes)
                .unwrap_err(),
            PrepareError::Fatal(invalid("invalid surface pixel buffer"))
        );
    }
}

#[test]
fn malformed_frames_and_commands_are_rejected() {
    for p in [
        PixelFrame {
            stride: usize::MAX,
            ..pixels()
        },
        PixelFrame {
            stride: 3,
            ..pixels()
        },
        PixelFrame {
            size: (0, 2),
            ..pixels()
        },
        PixelFrame {
            rgba: vec![1; 9].into(),
            ..pixels()
        },
    ] {
        assert!(p.pack(MAX_BYTES, FrameLimit::AggregateBytes).is_err())
    }
    assert!(matches!(
        pixels().pack(7, FrameLimit::AggregateBytes),
        Err(PrepareError::Limit(FrameLimit::AggregateBytes))
    ));
    assert!(pixels().pack(8, FrameLimit::AggregateBytes).is_ok());
    assert!(
        SurfaceFrame::Pixels(pixels())
            .accept(1, 2, (2, 2), None, MAX_BYTES)
            .is_err()
    );
    let mut draw = SurfaceDraw::builder(1);
    assert!(draw.pop_clip().is_err());
    assert!(
        draw.push_clip(Rect::new(0., 0., f64::INFINITY, 1.))
            .is_err()
    );
    draw.push_clip(Rect::new(0., 0., 2., 2.)).unwrap();
    assert!(draw.finish().is_err());
}
