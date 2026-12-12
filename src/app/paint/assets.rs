use std::{
    fs::File,
    io::{BufReader, Cursor},
    sync::Arc,
};

use anyrender::PaintScene;
use base64::{Engine, engine::general_purpose::STANDARD};
use image::{ImageFormat, ImageReader, Limits};
use kurbo::{Affine, BezPath, Cap, Circle, Join, Rect, Stroke};
use peniko::{Blob, Color, Fill, ImageAlphaType, ImageBrush, ImageData};
use taffy::geometry::Size;

use super::AA;

pub(super) enum Asset {
    Raster(ImageBrush),
    Icon(&'static str),
    Missing,
}

impl Asset {
    pub fn load(source: &str) -> Self {
        let icon = match source.strip_prefix("icon:") {
            Some("check") => "check",
            Some("plus") => "plus",
            Some("close") => "close",
            Some("search") => "search",
            Some("chevron_down") => "chevron_down",
            Some("chevron_right") => "chevron_right",
            Some("menu") => "menu",
            Some("image") => "image",
            Some("sun") => "sun",
            Some("moon") => "moon",
            Some("info") => "info",
            Some("warning") => "warning",
            Some("circle") => "circle",
            Some(_) => return Asset::Missing,
            None => return load_image(source).map_or(Asset::Missing, Asset::Raster),
        };
        Asset::Icon(icon)
    }

    pub fn size(&self, scale: f32, text_size: f32) -> Size<f32> {
        match self {
            Asset::Raster(brush) => {
                let (w, h) = (brush.image.width as f32, brush.image.height as f32);
                let fit = (256.0 / w.max(h)).min(1.0) * scale;
                Size {
                    width: w * fit,
                    height: h * fit,
                }
            }
            Asset::Icon(_) => Size {
                width: text_size * scale,
                height: text_size * scale,
            },
            Asset::Missing => Size::ZERO,
        }
    }

    pub fn draw(&self, target: &mut impl PaintScene, rect: Rect, transform: Affine, ink: Color) {
        match self {
            Asset::Raster(image) => {
                let width = f64::from(image.image.width);
                let height = f64::from(image.image.height);
                let fit = (rect.width() / width).min(rect.height() / height);
                let origin =
                    rect.center().to_vec2() - kurbo::Vec2::new(width * fit, height * fit) / 2.0;
                target.draw_image(
                    image.as_ref(),
                    transform * Affine::translate(origin) * Affine::scale(fit),
                );
            }
            Asset::Icon(name) => draw_icon(target, name, rect, transform, ink),
            Asset::Missing => (),
        }
    }
}

fn load_image(source: &str) -> Option<ImageBrush> {
    let mut limits = Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(64 * 1024 * 1024);
    let image = if let Some((mime, payload)) = source
        .strip_prefix("data:")
        .and_then(|value| value.split_once(','))
    {
        if payload.len() > 16 * 1024 * 1024 {
            return None;
        }
        let format = match mime {
            "image/png;base64" => ImageFormat::Png,
            "image/jpeg;base64" => ImageFormat::Jpeg,
            _ => return None,
        };
        let bytes = STANDARD.decode(payload).ok()?;
        let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
        reader.limits(limits);
        reader.decode().ok()?
    } else {
        let metadata = std::fs::metadata(source).ok()?;
        if !metadata.is_file() || metadata.len() > 16 * 1024 * 1024 {
            return None;
        }
        let file = File::open(source).ok()?;
        let mut reader = ImageReader::new(BufReader::new(file))
            .with_guessed_format()
            .ok()?;
        reader.limits(limits);
        reader.decode().ok()?
    }
    .into_rgba8();
    let (width, height) = image.dimensions();
    Some(ImageBrush::new(ImageData {
        data: Blob::new(Arc::new(image.into_raw())),
        format: peniko::ImageFormat::Rgba8,
        alpha_type: ImageAlphaType::Alpha,
        width,
        height,
    }))
}

fn draw_icon<T: PaintScene>(target: &mut T, name: &str, rect: Rect, transform: Affine, ink: Color) {
    let size = rect.width().min(rect.height());
    let t = transform
        * Affine::translate(rect.center().to_vec2())
        * Affine::scale(size / 24.0)
        * Affine::translate((-12.0, -12.0));
    let stroke = Stroke::new(1.65)
        .with_caps(Cap::Round)
        .with_join(Join::Round);
    let mut path = BezPath::new();
    let mut line = |points: &[(f64, f64)]| {
        path.move_to(points[0]);
        for &point in &points[1..] {
            path.line_to(point);
        }
    };
    let circle = |target: &mut T, center: (f64, f64), radius| {
        target.stroke(&stroke, t, ink, None, &Circle::new(center, radius), AA)
    };
    match name {
        "check" => line(&[(5.0, 12.0), (10.0, 17.0), (19.0, 7.0)]),
        "plus" => {
            line(&[(5.0, 12.0), (19.0, 12.0)]);
            line(&[(12.0, 5.0), (12.0, 19.0)]);
        }
        "close" => {
            line(&[(6.0, 6.0), (18.0, 18.0)]);
            line(&[(6.0, 18.0), (18.0, 6.0)]);
        }
        "search" => {
            circle(target, (10.0, 10.0), 5.5);
            line(&[(14.0, 14.0), (19.5, 19.5)]);
        }
        "chevron_down" => line(&[(5.5, 9.0), (12.0, 15.5), (18.5, 9.0)]),
        "chevron_right" => line(&[(9.0, 5.5), (15.5, 12.0), (9.0, 18.5)]),
        "menu" => {
            for y in [6.0, 12.0, 18.0] {
                line(&[(5.0, y), (19.0, y)]);
            }
        }
        "image" => {
            target.stroke(
                &stroke,
                t,
                ink,
                None,
                &Rect::new(3.5, 4.5, 20.5, 19.5).to_rounded_rect(2.0),
                AA,
            );
            circle(target, (9.0, 9.0), 1.5);
            line(&[
                (4.0, 17.0),
                (8.0, 13.0),
                (11.0, 16.0),
                (15.0, 11.0),
                (20.0, 16.0),
            ]);
        }
        "sun" => {
            circle(target, (12.0, 12.0), 4.0);
            for i in 0..8 {
                let (s, c) = (f64::from(i) * std::f64::consts::FRAC_PI_4).sin_cos();
                line(&[
                    (12.0 + c * 7.0, 12.0 + s * 7.0),
                    (12.0 + c * 9.5, 12.0 + s * 9.5),
                ]);
            }
        }
        "moon" => {
            path.move_to((12.0, 3.0));
            path.curve_to((7.0, 12.0), (12.0, 17.0), (21.0, 12.0));
            path.curve_to((21.0, 17.0), (17.0, 21.0), (12.0, 21.0));
            path.curve_to((0.0, 21.0), (0.0, 3.0), (12.0, 3.0));
            path.close_path();
        }
        "info" | "warning" => {
            if name == "info" {
                circle(target, (12.0, 12.0), 8.5);
                line(&[(12.0, 11.0), (12.0, 16.0)]);
            } else {
                line(&[(12.0, 3.0), (21.0, 20.0), (3.0, 20.0), (12.0, 3.0)]);
                line(&[(12.0, 9.0), (12.0, 13.0)]);
            }
            let dot = if name == "info" { 7.7 } else { 16.5 };
            target.fill(
                Fill::NonZero,
                t,
                ink,
                None,
                &Circle::new((12.0, dot), 0.9),
                AA,
            );
        }
        "circle" => circle(target, (12.0, 12.0), 8.5),
        _ => (),
    }
    if !path.elements().is_empty() {
        target.stroke(&stroke, t, ink, None, &path, AA);
    }
}
