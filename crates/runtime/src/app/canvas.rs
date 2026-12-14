use std::{cell::RefCell, collections::VecDeque, str::SplitAsciiWhitespace};

use anyhow::{Context, Result, bail, ensure};
use anyrender::{AntiAliasing, PaintScene};
use kurbo::{Affine, BezPath, Cap, Join, Point, Rect, Stroke};
use peniko::{Color, Fill, Gradient};

const AA: AntiAliasing = AntiAliasing::Enabled;
const MAX_SOURCE: usize = 256 * 1024;
const MAX_COMMANDS: usize = 4096;
const MAX_POINTS: usize = 16384;
const MAX_DEPTH: usize = 32;
const MAX_VALUE: f64 = 1_000_000.0;
const CACHE_ENTRIES: usize = 8;

thread_local! {
    // Validation warms this cache at the attribute boundary. Dynamic frames only
    // keep a small working set, even when canvases are rendered in several windows.
    static CACHE: RefCell<VecDeque<(Box<str>, Canvas)>> = const { RefCell::new(VecDeque::new()) };
}

#[derive(Default)]
enum Space {
    #[default]
    Logical,
    Centered,
    Contain(f64, f64),
    Stretch(f64, f64),
}

struct Canvas {
    space: Space,
    commands: Vec<Command>,
}

enum Brush {
    Solid(Color),
    Gradient(Box<Gradient>),
}

struct Shape {
    path: BezPath,
    transform: Affine,
    rule: Fill,
}

enum Command {
    Fill(Shape, Brush),
    Stroke(Shape, Stroke, Brush),
    Clip(Shape),
    PopClip,
}

enum Layer {
    Transform(Affine),
    Clip,
}

/// Validate a canvas attribute before it is published to the live scene.
pub(super) fn validate(source: &str) -> Result<()> {
    if source.is_empty() {
        return Ok(());
    }
    with_canvas(source, |_| ())
}

/// Draw an accepted display list in the node's physical content rect.
/// The caller supplies the node's rounded outer clip; this function also
/// clips to the content rect so a canvas cannot paint the node's padding.
pub(super) fn draw(
    scene: &mut impl PaintScene,
    source: &str,
    content: Rect,
    transform: Affine,
    scale: f64,
) {
    if source.is_empty() || content.width() <= 0.0 || content.height() <= 0.0 || scale <= 0.0 {
        return;
    }
    // Attributes::set rejects invalid lists. An evicted entry is simply decoded again.
    let _ = with_canvas(source, |canvas| {
        canvas.draw(scene, content, transform, scale)
    });
}

fn with_canvas<T>(source: &str, use_canvas: impl FnOnce(&Canvas) -> T) -> Result<T> {
    CACHE.with_borrow_mut(|cache| {
        let entry = if let Some(index) = cache.iter().position(|(key, _)| key.as_ref() == source) {
            cache.remove(index).expect("known cache index")
        } else {
            let entry = (source.into(), Canvas::parse(source)?);
            if cache.len() == CACHE_ENTRIES {
                cache.pop_front();
            }
            entry
        };
        let result = use_canvas(&entry.1);
        cache.push_back(entry);
        Ok(result)
    })
}

impl Canvas {
    fn parse(source: &str) -> Result<Self> {
        ensure!(
            source.len() <= MAX_SOURCE,
            "canvas display list is too large"
        );
        let mut canvas = Self {
            space: Space::default(),
            commands: Vec::new(),
        };
        let mut transform = Affine::IDENTITY;
        let mut layers = Vec::new();
        let mut remaining_points = MAX_POINTS;
        let mut lines = source.lines().filter(|line| !line.trim().is_empty());
        let header = lines.next().context("missing canvas header")?;
        let mut words = header.split_ascii_whitespace();
        ensure!(
            next(&mut words)? == "v1",
            "unsupported canvas display list version"
        );
        canvas.space = match next(&mut words)? {
            "logical" => Space::Logical,
            "center" => Space::Centered,
            "contain" => Space::Contain(positive(&mut words)?, positive(&mut words)?),
            "stretch" => Space::Stretch(positive(&mut words)?, positive(&mut words)?),
            _ => bail!("unknown canvas coordinate space"),
        };
        end(&mut words)?;
        for (index, line) in lines.enumerate() {
            ensure!(index < MAX_COMMANDS, "canvas has too many commands");
            let mut words = line.split_ascii_whitespace();
            let result = (|| -> Result<()> {
                match next(&mut words)? {
                    "fill" => {
                        let rule = rule(&mut words)?;
                        let brush = brush(&mut words)?;
                        let path = path(&mut words, &mut remaining_points)?;
                        canvas.commands.push(Command::Fill(
                            Shape {
                                path,
                                transform,
                                rule,
                            },
                            brush,
                        ));
                    }
                    "stroke" => {
                        let width = positive(&mut words)?;
                        let cap = match next(&mut words)? {
                            "butt" => Cap::Butt,
                            "round" => Cap::Round,
                            "square" => Cap::Square,
                            _ => bail!("invalid canvas stroke cap"),
                        };
                        let join = match next(&mut words)? {
                            "bevel" => Join::Bevel,
                            "round" => Join::Round,
                            "miter" => Join::Miter,
                            _ => bail!("invalid canvas stroke join"),
                        };
                        let stroke = Stroke::new(width).with_caps(cap).with_join(join);
                        let brush = brush(&mut words)?;
                        let path = path(&mut words, &mut remaining_points)?;
                        canvas.commands.push(Command::Stroke(
                            Shape {
                                path,
                                transform,
                                rule: Fill::NonZero,
                            },
                            stroke,
                            brush,
                        ));
                    }
                    "clip" => {
                        ensure!(
                            layers.len() < MAX_DEPTH,
                            "canvas layers are nested too deeply"
                        );
                        let rule = rule(&mut words)?;
                        let path = path(&mut words, &mut remaining_points)?;
                        layers.push(Layer::Clip);
                        canvas.commands.push(Command::Clip(Shape {
                            path,
                            transform,
                            rule,
                        }));
                    }
                    "transform" => {
                        ensure!(
                            layers.len() < MAX_DEPTH,
                            "canvas layers are nested too deeply"
                        );
                        let mut matrix = [0.0; 6];
                        for value in &mut matrix {
                            *value = number(&mut words)?;
                        }
                        let combined = transform * Affine::new(matrix);
                        let det = combined.determinant().abs();
                        ensure!(
                            det >= 1e-12
                                && combined.as_coeffs().iter().all(|n| n.abs() <= MAX_VALUE),
                            "canvas transform is singular or out of range"
                        );
                        layers.push(Layer::Transform(transform));
                        transform = combined;
                    }
                    "end" => match layers
                        .pop()
                        .context("canvas layer has no opening command")?
                    {
                        Layer::Transform(parent) => transform = parent,
                        Layer::Clip => canvas.commands.push(Command::PopClip),
                    },
                    _ => bail!("unknown canvas command"),
                }
                end(&mut words)
            })();
            result.with_context(|| format!("canvas command {}", index + 1))?;
        }
        ensure!(layers.is_empty(), "canvas layer is not closed");
        Ok(canvas)
    }

    fn draw(&self, scene: &mut impl PaintScene, content: Rect, transform: Affine, scale: f64) {
        if self.commands.is_empty() {
            return;
        }
        let origin = Affine::translate(content.origin().to_vec2());
        let base = transform
            * match self.space {
                Space::Logical => origin * Affine::scale(scale),
                Space::Centered => {
                    Affine::translate(content.center().to_vec2()) * Affine::scale(scale)
                }
                Space::Contain(width, height) => {
                    let fit = (content.width() / width).min(content.height() / height);
                    Affine::translate(content.center().to_vec2())
                        * Affine::scale(fit)
                        * Affine::translate((-width / 2.0, -height / 2.0))
                }
                Space::Stretch(width, height) => {
                    origin
                        * Affine::scale_non_uniform(
                            content.width() / width,
                            content.height() / height,
                        )
                }
            };
        scene.push_clip_layer(Fill::NonZero, transform, &content);
        for command in &self.commands {
            match command {
                Command::Fill(shape, Brush::Solid(color)) => scene.fill(
                    shape.rule,
                    base * shape.transform,
                    *color,
                    None,
                    &shape.path,
                    AA,
                ),
                Command::Fill(shape, Brush::Gradient(gradient)) => scene.fill(
                    shape.rule,
                    base * shape.transform,
                    gradient.as_ref(),
                    None,
                    &shape.path,
                    AA,
                ),
                Command::Stroke(shape, stroke, Brush::Solid(color)) => scene.stroke(
                    stroke,
                    base * shape.transform,
                    *color,
                    None,
                    &shape.path,
                    AA,
                ),
                Command::Stroke(shape, stroke, Brush::Gradient(gradient)) => scene.stroke(
                    stroke,
                    base * shape.transform,
                    gradient.as_ref(),
                    None,
                    &shape.path,
                    AA,
                ),
                Command::Clip(shape) => {
                    scene.push_clip_layer(shape.rule, base * shape.transform, &shape.path)
                }
                Command::PopClip => scene.pop_layer(),
            }
        }
        scene.pop_layer();
    }
}

fn next<'a>(words: &mut SplitAsciiWhitespace<'a>) -> Result<&'a str> {
    words.next().context("incomplete canvas command")
}

fn end(words: &mut SplitAsciiWhitespace<'_>) -> Result<()> {
    ensure!(words.next().is_none(), "unexpected canvas command argument");
    Ok(())
}

fn number(words: &mut SplitAsciiWhitespace<'_>) -> Result<f64> {
    let number: f64 = next(words)?.parse().context("invalid canvas number")?;
    ensure!(
        number.abs() <= MAX_VALUE,
        "canvas number is not finite or is too large"
    );
    Ok(number)
}

fn positive(words: &mut SplitAsciiWhitespace<'_>) -> Result<f64> {
    let value = number(words)?;
    ensure!(value >= 1e-6, "canvas dimension must be at least 0.000001");
    Ok(value)
}

fn point(words: &mut SplitAsciiWhitespace<'_>) -> Result<Point> {
    Ok(Point::new(number(words)?, number(words)?))
}

fn color(words: &mut SplitAsciiWhitespace<'_>) -> Result<Color> {
    let rgba: u32 = next(words)?.parse().context("invalid canvas RGBA color")?;
    let [r, g, b, a] = rgba.to_be_bytes();
    Ok(Color::from_rgba8(r, g, b, a))
}

fn rule(words: &mut SplitAsciiWhitespace<'_>) -> Result<Fill> {
    match next(words)? {
        "nonzero" => Ok(Fill::NonZero),
        "evenodd" => Ok(Fill::EvenOdd),
        _ => bail!("invalid canvas fill rule"),
    }
}

fn brush(words: &mut SplitAsciiWhitespace<'_>) -> Result<Brush> {
    let mut gradient = match next(words)? {
        "solid" => return Ok(Brush::Solid(color(words)?)),
        "linear" => {
            let from = point(words)?;
            let to = point(words)?;
            ensure!(
                from.distance(to) >= 1e-6,
                "canvas linear gradient has no length"
            );
            Gradient::new_linear(from, to)
        }
        "radial" => Gradient::new_radial(point(words)?, positive(words)? as f32),
        _ => bail!("unknown canvas brush"),
    };
    let count: usize = next(words)?
        .parse()
        .context("invalid canvas gradient stop count")?;
    ensure!(
        (2..=64).contains(&count),
        "canvas gradient must have 2–64 stops"
    );
    let mut previous = 0.0;
    for _ in 0..count {
        let offset = number(words)?;
        ensure!(
            (previous..=1.0).contains(&offset),
            "canvas gradient stops must be ordered within 0–1"
        );
        previous = offset;
        gradient.stops.push((offset as f32, color(words)?).into());
    }
    Ok(Brush::Gradient(Box::new(gradient)))
}

fn path(words: &mut SplitAsciiWhitespace<'_>, remaining: &mut usize) -> Result<BezPath> {
    let mut path = BezPath::new();
    let mut started = false;
    let mut drawable = false;
    while let Some(segment) = words.next() {
        let cost = match segment {
            "M" | "L" | "Z" => 1,
            "Q" => 2,
            "C" => 3,
            _ => bail!("invalid canvas path segment"),
        };
        ensure!(*remaining >= cost, "canvas has too many path points");
        *remaining -= cost;
        if segment == "M" {
            path.move_to(point(words)?);
            started = true;
            continue;
        }
        ensure!(started, "canvas subpath must start with a move");
        match segment {
            "L" => path.line_to(point(words)?),
            "Q" => path.quad_to(point(words)?, point(words)?),
            "C" => path.curve_to(point(words)?, point(words)?, point(words)?),
            "Z" => {
                path.close_path();
                started = false;
                continue;
            }
            _ => unreachable!(),
        }
        drawable = true;
    }
    ensure!(drawable, "canvas path must contain a line or curve");
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyrender::ImageRenderer;
    use anyrender_vello_cpu::VelloCpuImageRenderer;

    #[test]
    fn composes_curves_gradients_transforms_and_scope_clip() {
        let source = "v1 logical\n\
            transform 1 0 0 1 2 1\n\
            clip nonzero M 0 0 L 4 0 L 4 4 L 0 4 Z\n\
            fill nonzero linear 0 0 4 0 2 0 4278190335 1 65535 M -2 -2 L 8 -2 Q 9 4 8 8 C 6 9 1 9 -2 8 Z\n\
            end\n\
            end\n\
            fill nonzero solid 16711935 M 0 0 L 1 0 L 1 1 L 0 1 Z";
        validate(source).unwrap();
        let mut renderer = VelloCpuImageRenderer::new(20, 16);
        let mut pixels = Vec::new();
        renderer.render_to_vec(
            |scene| {
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    Color::WHITE,
                    None,
                    &Rect::new(0.0, 0.0, 20.0, 16.0),
                    AA,
                );
                draw(
                    scene,
                    source,
                    Rect::new(2.0, 2.0, 18.0, 14.0),
                    Affine::IDENTITY,
                    2.0,
                );
            },
            &mut pixels,
        );
        let at = |x: usize, y: usize| &pixels[4 * (20 * y + x)..][..4];
        assert!(at(7, 6)[0] > at(7, 6)[2], "red side of gradient");
        assert!(at(13, 6)[2] > at(13, 6)[0], "blue side of gradient");
        assert_eq!(at(14, 6), [255, 255, 255, 255], "right of the clip");
        assert_eq!(
            at(2, 2),
            [0, 255, 0, 255],
            "sibling outside the restored clip"
        );
    }

    #[test]
    fn fuzz_display_lists_and_geometry_limits() {
        let mut seed = crate::app::test_seed::Seed(0xcafe_42de);
        let fill = "fill nonzero linear 0 0 4 0 2 0 255 1 65535 M 0 0 Q 1 2 3 4 C 5 6 7 8 9 0 Z";
        let tokens: Vec<_> = fill.split_ascii_whitespace().collect();
        let bad = ["NaN", "inf", "-Inf", "1e999", "-1000001", "界", "?", "\0"];
        for _ in 0..384 {
            let mut words = tokens.clone();
            let at = seed.below(words.len());
            words[at] = bad[seed.below(bad.len())];
            assert!(Canvas::parse(&format!("v1 logical\n{}", words.join(" "))).is_err());
        }

        let clip = "clip evenodd M 0 0 L 2 2\n";
        let transform = "transform 1 0 0 1 0 0\n";
        let mut nested = String::from("v1 logical\n");
        for depth in 1..=MAX_DEPTH + 1 {
            nested.push_str(if seed.below(2) == 0 { clip } else { transform });
            let source = format!("{nested}{fill}\n{}", "end\n".repeat(depth));
            assert_eq!(Canvas::parse(&source).is_ok(), depth <= MAX_DEPTH);
        }
        for extra in 0..=1 {
            let commands = "fill nonzero solid 0 M 0 0 L 1 1\n".repeat(MAX_COMMANDS + extra);
            let lines = " L 1 1".repeat(MAX_POINTS - 1 + extra);
            let points = format!("fill nonzero solid 0 M 0 0{lines}");
            for body in [commands, points] {
                assert_eq!(
                    Canvas::parse(&format!("v1 logical\n{body}")).is_ok(),
                    extra == 0
                );
            }
        }
    }

    #[test]
    fn rejects_invalid_geometry_without_poisoning_future_frames() {
        for source in [
            "v1 logical\nfill nonzero solid 255 L 10 10",
            "v1 logical\ntransform 1 0 0 0 0 0\nend",
            "v1 logical\ntransform 1 0 0 1 0 0",
            "v1 logical\nfill nonzero solid 255 M NaN 0 L 10 10",
            "v1 logical\nfill nonzero radial 1 1 1 2 1 255 0 0 M 0 0 L 10 10",
        ] {
            assert!(validate(source).is_err(), "accepted {source}");
        }
        assert!(
            validate("v1 contain 10 10\nfill evenodd solid 255 M 0 0 L 10 10 L 0 10 Z").is_ok()
        );
    }
}
