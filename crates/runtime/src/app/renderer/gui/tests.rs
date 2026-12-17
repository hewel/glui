use super::*;
use crate::app::NativeExt;
use crate::app::paint::{BoxShape, CornerShape};
use crate::app::{
    paint::list::{Border, BoxShadow, ClipShape, PaintItem as Item, Ring, Vector, VectorSource},
    style::ShadowLayer,
};
use anyrender::{BoxShadowKind, ImageRenderer};
use anyrender_vello_cpu::VelloCpuImageRenderer;
use kurbo::{Affine, Line, Rect, RoundedRectRadii, Vec2};

const ID: Affine = Affine::IDENTITY;
const SIZE: u32 = 64;
const CANVAS: Rect = Rect::new(0., 0., 64., 64.);
const PANEL: Rect = Rect::new(12., 14., 52., 50.);

#[test]
fn encoded_color_attachment() {
    use Format::*;
    assert_eq!(format(&[Bgra8UnormSrgb, Rgba8Unorm]), Some(Rgba8Unorm));
    assert_eq!(
        format(&[Bgra8UnormSrgb]).unwrap().remove_srgb_suffix(),
        Bgra8Unorm
    );
}

#[test]
fn scissors_merge_only_adjacent_draws_and_cull_empty_subtrees() {
    let mut list = PaintList::default();
    let fill = Item::Rect(CANVAS, Color::BLACK);
    list.push(ID, fill);
    list.push(
        Affine::scale(2.),
        Item::PushClip(ClipShape::Rect(Rect::new(-2., 4., 28., 40.))),
    );
    list.push(ID, fill);
    list.push(
        ID,
        Item::PushClip(ClipShape::Rect(Rect::new(57., 8., 60., 24.))),
    );
    list.push(ID, fill);
    list.push(ID, Item::PopClip);
    list.push(Affine::translate((1., 0.)), fill);
    list.push(ID, Item::PopClip);
    list.push(ID, fill);
    let mut batches = Batches::default();
    let Some((handle, mut pipeline)) = setup() else {
        return;
    };
    pipeline.prepare(
        &handle.device,
        &handle.queue,
        &mut batches,
        &mut list,
        (64, 64),
    );
    assert_eq!(batches.instances.len(), 4);
    assert!(batches.clips.is_empty());
    assert_eq!(
        batches
            .draws
            .iter()
            .map(|d| (d.scissor, d.range.clone()))
            .collect::<Vec<_>>(),
        [
            ([0, 0, 64, 64], 0..1),
            ([0, 8, 56, 56], 1..3),
            ([0, 0, 64, 64], 3..4)
        ]
    );
}

fn setup() -> Option<(DeviceHandle, Pipeline)> {
    let handle = pollster::block_on(WGPUContext::new().create_device_handle(None)).ok()?;
    let pipeline = Pipeline::new(&handle.device, Format::Rgba8Unorm);
    Some((handle, pipeline))
}

fn offscreen(
    handle: &DeviceHandle,
    pipeline: &mut Pipeline,
    list: &mut PaintList,
    (width, height): (u32, u32),
) -> Vec<u8> {
    let stride = (width * 4).next_multiple_of(256);
    let device = &handle.device;
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("GUI parity"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: Format::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: (stride * height).into(),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut batches = Batches::default();
    pipeline.prepare(device, &handle.queue, &mut batches, list, (width, height));
    let mut encoder = pipeline.encode(
        device,
        &handle.queue,
        &texture.create_view(&Default::default()),
        list.clear.unwrap_or(Color::TRANSPARENT),
        &batches,
    );
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &readback,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(stride),
                rows_per_image: None,
            },
        },
        texture.size(),
    );
    handle.queue.submit([encoder.finish()]);
    let slice = readback.slice(..);
    slice.map_async(wgpu::MapMode::Read, |result| result.unwrap());
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    let data = slice.get_mapped_range().unwrap();
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for row in data.chunks_exact(stride as usize) {
        pixels.extend_from_slice(&row[..width as usize * 4]);
    }
    pixels
}

#[test]
fn surface_updates_preserve_earlier_draws_and_recover_from_missing_bases() {
    use crate::{PixelDamage, SurfaceImageMeta};
    use peniko::{Blob, ImageAlphaType, ImageBrush, ImageData, ImageFormat};

    let Some((handle, mut pipeline)) = setup() else {
        return;
    };
    let bounds = Rect::new(0., 0., 4., 4.);
    let patch = |base_revision| {
        Some(PixelDamage {
            base_revision,
            rect: Rect::new(2., 1., 3., 3.),
        })
    };
    let push = |list: &mut PaintList, epoch, revision, damage, pixels: &[u8]| {
        let index = list.images.len();
        list.push(
            Affine::translate((index as f64 * 4., 0.)),
            Item::Image(index),
        );
        let brush = ImageBrush::new(ImageData {
            data: Blob::new(Arc::new(pixels.to_vec())),
            format: ImageFormat::Rgba8,
            alpha_type: ImageAlphaType::AlphaPremultiplied,
            width: 4,
            height: 4,
        });
        list.images.push((
            bounds,
            brush,
            Some(SurfaceImageMeta {
                generation: 9,
                epoch,
                revision,
                damage,
            }),
        ));
    };
    let red = [255, 0, 0, 255].repeat(16);
    let mut patched = red.clone();
    patched[24..28].copy_from_slice(&[0, 255, 0, 255]);
    patched[40..44].copy_from_slice(&[0, 255, 0, 255]);
    let blue = [0, 0, 255, 255].repeat(16);
    let mut list = PaintList::default();
    push(&mut list, 1, 1, None, &red);
    push(&mut list, 1, 2, patch(1), &patched);
    push(&mut list, 1, 4, patch(3), &blue);
    let pixels = offscreen(&handle, &mut pipeline, &mut list, (12, 4));
    for (i, row) in pixels.chunks_exact(48).enumerate() {
        for (actual, expected) in row.chunks_exact(16).zip([&red, &patched, &blue]) {
            assert_eq!(actual, &expected[i * 16..][..16]);
        }
    }

    list.clear();
    push(&mut list, 2, 5, patch(4), &red);
    assert_eq!(offscreen(&handle, &mut pipeline, &mut list, (4, 4)), red);
    pipeline.resources.images.begin(123);
    list.clear();
    push(&mut list, 2, 6, patch(5), &patched);
    assert_eq!(
        offscreen(&handle, &mut pipeline, &mut list, (4, 4)),
        patched
    );
    let mut fresh = Pipeline::new(&handle.device, Format::Rgba8Unorm);
    assert_eq!(offscreen(&handle, &mut fresh, &mut list, (4, 4)), patched);
}

#[test]
fn retained_geometry_matches_full_uploads() {
    let Some((handle, mut pipeline)) = setup() else {
        return;
    };
    let mut frame = |count: usize, edits: &[usize], radius: f64, size| {
        let mut list = PaintList::default();
        list.push(
            ID,
            Item::PushClip(ClipShape::RoundedRect(BoxShape::round(
                CANVAS.to_rounded_rect(radius),
            ))),
        );
        for i in 0..count {
            let x = (i % 32 * 2) as f64;
            let y = (i / 32 * 2) as f64;
            let color = if edits.contains(&i) {
                Color::WHITE
            } else {
                Color::BLACK
            };
            list.push(ID, Item::Rect(Rect::new(x, y, x + 2., y + 2.), color));
        }
        list.push(ID, Item::PopClip);
        let actual = offscreen(&handle, &mut pipeline, &mut list, size);
        let mut fresh = Pipeline::new(&handle.device, Format::Rgba8Unorm);
        let expected = offscreen(&handle, &mut fresh, &mut list, size);
        assert!(
            actual == expected,
            "count={count} edits={edits:?} radius={radius}"
        );
        pipeline.uploaded_bytes
    };
    let size = (64, 64);
    let instance = size_of::<batch::Instance>() as u64;
    let full = frame(256, &[], 3., size);
    assert_eq!(frame(256, &[], 3., size), 0);
    let small = frame(256, &[80], 3., size);
    assert_eq!(small, instance);
    assert!(small * 10 < full);
    assert_eq!(frame(256, &[34, 80, 245], 3., size), 2 * instance);
    assert_eq!(
        frame(256, &[34, 80, 245], 8., size),
        size_of::<batch::Shape>() as u64
    );
    assert_eq!(frame(512, &[], 8., size), 512 * instance);
    assert_eq!(frame(64, &[], 8., size), 0);
    assert_eq!(frame(80, &[40, 73], 8., size), 17 * instance);
    assert_eq!(frame(80, &[40, 73], 8., (80, 64)), 16);
}

#[test]
fn retained_curve_changes_update_only_the_affected_record() {
    use CornerShape::{Continuous, Round};

    let Some((handle, mut pipeline)) = setup() else {
        return;
    };
    let mut frame = |clip, fill| {
        let mut list = PaintList::default();
        let rounded = PANEL.to_rounded_rect(10.);
        list.push(
            ID,
            Item::PushClip(ClipShape::RoundedRect(BoxShape::new(rounded, clip))),
        );
        // Expose the left corners of the fill and the right corners of the clip.
        list.push(
            Affine::translate((5., 0.)),
            Item::RoundedRect(BoxShape::new(rounded, fill), Color::WHITE),
        );
        list.push(ID, Item::PopClip);
        let pixels = offscreen(&handle, &mut pipeline, &mut list, (SIZE, SIZE));
        let mut fresh = Pipeline::new(&handle.device, Format::Rgba8Unorm);
        assert!(pixels == offscreen(&handle, &mut fresh, &mut list, (SIZE, SIZE)));
        (pixels, pipeline.uploaded_bytes)
    };
    let (round, _) = frame(Round, Round);
    let (clipped, bytes) = frame(Continuous, Round);
    assert_eq!(bytes, size_of::<batch::Shape>() as u64);
    assert!(clipped != round);
    let (both, bytes) = frame(Continuous, Continuous);
    assert_eq!(bytes, size_of::<batch::Instance>() as u64);
    assert!(both != clipped);
    assert_eq!(frame(Continuous, Continuous).1, 0);
    assert!(frame(Continuous, Round).0 == clipped);
    assert!(frame(Round, Round).0 == round);
}

#[test]
#[ignore = "requires GLUI_COMPILER pointing to the built Gleam fork"]
fn compiled_corner_styles_match_static_and_dynamic_shoulders() -> anyhow::Result<()> {
    use glui_bytecode::{Modifier, Package, StyleField, StyleRule, StyleSource, StyleValue};
    use glui_runtime_core::{
        ElementState, InputEvent, MouseButton, PointerKind, Session, Viewport,
    };
    use std::{fs, path::Path, process::Command};

    let compiler = fs::canonicalize(std::env::var("GLUI_COMPILER")?)?;
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let temp = tempfile::tempdir()?;
    let project = temp.path();
    fs::create_dir(project.join("src"))?;
    let sdk = repo.join("packages/glui").canonicalize()?;
    for file in ["gleam.toml", "manifest.toml"] {
        let config = fs::read_to_string(repo.join("examples").join(file))?;
        fs::write(
            project.join(file),
            config.replace("\"../packages/glui\"", &format!("{sdk:?}")),
        )?;
    }
    fs::write(
        project.join("src/main.gleam"),
        r#"import glui
import glui/style as s

pub fn init() { False }
pub fn update(toggled: Bool, _msg: Nil) { !toggled }
pub fn view(toggled: Bool) {
  glui.row([
    glui.column([]) |> glui.style([
      s.w_px(100), s.h_px(100), s.bg(0), s.rounded_px(24),
      s.corners_continuous(), s.hover([s.corners_round()]),
    ]),
    glui.column([]) |> glui.on("click", fn(_) { Nil }) |> glui.style([
      s.w_px(100), s.h_px(100), s.bg(0), s.rounded_px(24),
      case toggled {
        True -> s.corners_continuous()
        False -> s.corners_round()
      },
    ]),
  ]) |> glui.style([s.bg(0xffffff), s.start()])
}"#,
    )?;
    let status = Command::new(compiler)
        .current_dir(project)
        .env("GLUI_ENTRY", "main")
        .arg("check")
        .status()?;
    assert!(status.success());
    let package = Package::decode(&fs::read(project.join("application.glui"))?)
        .map_err(anyhow::Error::msg)?;
    let base = StyleRule::default();
    for (rule, mode) in [(base, 1), (base.and("hover", 0).unwrap(), 0)] {
        assert!(package.template.styles.iter().any(|style| {
            style.declarations.iter().any(|d| {
                d.rule == rule
                    && d.value == StyleValue::Number(StyleField::CornerShape, [mode, 0, 0, 0])
            })
        }));
    }
    assert!(package.template.subs[0].sites.iter().any(|site| {
        site.modifiers
            .iter()
            .any(|m| matches!(m, Modifier::Style(StyleSource::Dynamic(_))))
    }));

    let size = (200, 100);
    let mut session = Session::new(package, Viewport { size, scale: 1. })?;
    let (handle, mut pipeline) = setup().expect("compiled GPU test requires a wgpu adapter");
    let mut list = PaintList::default();
    let mut cpu = VelloCpuImageRenderer::new(size.0, size.1);
    let mut pixels = Vec::new();
    for (step, toggled) in [false, true, false].into_iter().enumerate() {
        if step != 0 {
            for state in [ElementState::Pressed, ElementState::Released] {
                session.handle(InputEvent::PointerButton {
                    position: (150., 50.).into(),
                    kind: PointerKind::Mouse,
                    button: MouseButton::Left,
                    state,
                })?;
            }
        }
        session.prepare_frame()?.record_into(&mut list);
        let check = |rgba: &[u8]| {
            let left = &rgba[16 * 4..32 * 4];
            let right = &rgba[116 * 4..132 * 4];
            assert_eq!(left == right, toggled);
        };
        cpu.reset();
        cpu.render_to_vec(|scene| list.lower_to(scene), &mut pixels);
        check(&pixels);
        check(&offscreen(&handle, &mut pipeline, &mut list, size));
    }
    Ok(())
}

#[test]
fn bordered_fills_match_single_outer_coverage_and_vello_cpu() {
    let Some((handle, mut pipeline)) = setup() else {
        return;
    };
    let size = (SIZE, SIZE);
    for (mode, radius) in [(0, 16), (1, 11)] {
        let mut root = node(1, Kind::Column, None, &[]);
        root.attrs.extra_mut().transparent = true;
        let mut raw = glui_bytecode::Style::default();
        for (name, value) in [
            ("width", 56),
            ("height", 32),
            ("radius", radius),
            ("corner_shape", mode),
            ("background", 0xffffff),
        ] {
            raw.property(Default::default(), name, [value, 0, 0, 0])
                .unwrap();
        }
        let mut scene = Scene {
            nodes: vec![root, node(2, Kind::Column, Some(0), &[])],
            ..Default::default()
        };
        scene.reindex();
        let mut draw = |raw: &glui_bytecode::Style, name| {
            scene.nodes[1].style = raw.into();
            let mut list = paint(&mut Painter::default(), &scene, size, 1., None);
            compare(&handle, &mut pipeline, &mut list, size, name)
        };
        let single = draw(&raw, "single contour");
        raw.property(Default::default(), "border", [2, 0xffffff, 0, 0])
            .unwrap();
        if mode == 1 {
            raw.property(
                Default::default(),
                "gradient_rgba",
                [0xff, 0x200000ff, 45, 0],
            )
            .unwrap();
        }
        let bordered = draw(&raw, "opaque bordered fill");
        let mut edges = 0;
        for (a, b) in single.chunks_exact(4).zip(bordered.chunks_exact(4)) {
            assert!(a[3].abs_diff(b[3]) <= 5, "{a:?} vs {b:?}");
            if (10..245).contains(&a[3]) {
                edges += 1;
                assert!(b[3].abs_diff(b[1]) <= 5, "dark bleed: {b:?}");
            }
        }
        assert!(edges > 0);
    }
}

#[test]
fn continuous_corner_matches_supersampled_area() {
    let Some((handle, mut pipeline)) = setup() else {
        return;
    };
    let shape = BoxShape::new(PANEL.to_rounded_rect(9.), CornerShape::Continuous);
    let inner = shape.border_inner([0.5; 4]).unwrap();
    let mut list = PaintList::default();
    list.push(ID, Item::RoundedRect(shape, Color::WHITE));
    let fill = offscreen(&handle, &mut pipeline, &mut list, (SIZE, SIZE));
    list.clear();
    list.borders.push(Border {
        shape,
        widths: [0.5; 4],
        colors: [Color::WHITE; 4],
    });
    list.push(ID, Item::Border(0));
    let border = offscreen(&handle, &mut pipeline, &mut list, (SIZE, SIZE));

    // Cover the entire top-left quadrant, including both shoulder endpoints.
    let mut worst_fill = 0;
    let mut worst_border = 0;
    for y in PANEL.y0 as usize..PANEL.center().y as usize {
        for x in PANEL.x0 as usize..PANEL.center().x as usize {
            let mut inside = 0;
            let mut stroke = 0;
            for j in 0..32 {
                for k in 0..32 {
                    let p = kurbo::Point::new(
                        x as f64 + (k as f64 + 0.5) / 32.,
                        y as f64 + (j as f64 + 0.5) / 32.,
                    );
                    if shape.contains(p) {
                        inside += 1;
                        stroke += u32::from(!inner.contains(p));
                    }
                }
            }
            let alpha = |n: u32| ((n * 255 + 512) / 1024) as u8;
            let i = (y * SIZE as usize + x) * 4 + 3;
            worst_fill = worst_fill.max(fill[i].abs_diff(alpha(inside)));
            worst_border = worst_border.max(border[i].abs_diff(alpha(stroke)));
        }
    }
    eprintln!("Continuous 32x32: fill max={worst_fill} hairline max={worst_border}");
    assert!(worst_fill <= 5 && worst_border <= 5);
}

#[test]
fn geometry_matches_vello_cpu() {
    check_geometry(CornerShape::Round);
}

#[test]
fn continuous_geometry_matches_vello_cpu() {
    check_geometry(CornerShape::Continuous);
}

fn check_geometry(corners: CornerShape) {
    let context = WGPUContext::new();
    let Ok(handle) = pollster::block_on(context.create_device_handle(None)) else {
        eprintln!("no wgpu adapter for offscreen parity");
        return;
    };
    eprintln!("GUI parity: {}", handle.adapter.get_info().name);
    let mut pipeline = Pipeline::new(&handle.device, Format::Rgba8Unorm);
    let mut list = PaintList::default();
    let mut failures = Vec::new();
    let mut check = |name: &'static str, max: u8, build: &dyn Fn(&mut PaintList)| {
        list.clear();
        list.viewport = CANVAS;
        build(&mut list);
        let gpu = offscreen(&handle, &mut pipeline, &mut list, (SIZE, SIZE));
        let mut cpu = Vec::new();
        VelloCpuImageRenderer::new(SIZE, SIZE)
            .render_to_vec(|target| list.lower_to(target), &mut cpu);
        assert!(cpu.iter().any(|&v| v != 0));
        let mut worst = 0;
        let mut flat = 0;
        let mut changed = 0;
        let mut total = 0usize;
        let mut location = (0, 0);
        for (pixel, (a, b)) in cpu.chunks_exact(4).zip(gpu.chunks_exact(4)).enumerate() {
            let x = pixel % 64;
            let y = pixel / 64;
            let diff = a.iter().zip(b).map(|(v, w)| v.abs_diff(*w)).max().unwrap();
            if diff > worst {
                worst = diff;
                location = (x, y);
            }
            if diff != 0 {
                changed += 1;
            }
            total += usize::from(diff);
            // Require exact equality everywhere the reference is locally constant.
            if (1..63).contains(&x)
                && (1..63).contains(&y)
                && [
                    pixel - 65,
                    pixel - 64,
                    pixel - 63,
                    pixel - 1,
                    pixel + 1,
                    pixel + 63,
                    pixel + 64,
                    pixel + 65,
                ]
                .iter()
                .all(|i| &cpu[i * 4..i * 4 + 4] == a)
            {
                flat = flat.max(diff);
            }
        }
        eprintln!(
            "{corners:?} {name}: flat={flat} max={worst} at {location:?} changed={changed} sum={total}"
        );
        // The expanded ring has two long, independently flattened shoulders
        // per corner on each contour. Keep the same per-pixel edge limit.
        let pixels = (SIZE * SIZE) as usize;
        let sum_limit = if corners == CornerShape::Continuous && name == "out-ring" {
            pixels * 2
        } else {
            pixels * 3 / 2
        };
        if flat != 0 || worst > max || total > sum_limit {
            failures.push(name);
        }
        if name == "gradient" {
            for y in 18..46 {
                let row = (y * 64 + 17) * 4;
                if gpu[row..row + 30 * 4] != cpu[row..row + 30 * 4] {
                    failures.push("gradient interior");
                    break;
                }
            }
        }
        if name == "hairline" && corners == CornerShape::Round {
            // Compare the corner to the actual area of an annulus independent
            // of how the CPU backend tessellates it.
            for y in 0..9 {
                for x in 0..9 {
                    let mut samples = 0;
                    for j in 0..32 {
                        for k in 0..32 {
                            let dx = (x * 32 + k) as f64 + 0.5;
                            let dy = (y * 32 + j) as f64 + 0.5;
                            if (8.5..9.).contains(&(dx.hypot(dy) / 32.)) {
                                samples += 1;
                            }
                        }
                    }
                    let alpha = gpu[((22 - y) * 64 + 20 - x) * 4 + 3];
                    assert!(alpha.abs_diff(((samples * 255 + 512) / 1024) as u8) <= 5);
                }
            }
        }
    };
    let ink = Color::from_rgb8(31, 129, 199);
    let r = BoxShape::new(PANEL.to_rounded_rect(9.), corners);
    let rotation = Affine::rotate_about(0.31, PANEL.center());
    if corners == CornerShape::Continuous {
        for (name, radius) in [("r2", 2.), ("r4", 4.), ("r16", 16.)] {
            let shape = BoxShape::new(PANEL.to_rounded_rect(radius), corners);
            check(name, 64, &|l| l.push(ID, Item::RoundedRect(shape, ink)));
        }
        for (name, width) in [("capsule", 64.), ("blend-r20", 52.), ("circle", 40.)] {
            let rect = Rect::new(32. - width / 2., 12., 32. + width / 2., 52.);
            let shape = BoxShape::new(rect.to_rounded_rect(20.), corners);
            check(name, 64, &|l| l.push(ID, Item::RoundedRect(shape, ink)));
        }
        let skew = Affine::new([1.15, 0.2, -0.3, 0.8, 4.8, 0.]);
        for (name, transform) in [("rotated-fill", rotation), ("scaled-skew", skew)] {
            check(name, 64, &|l| l.push(transform, Item::RoundedRect(r, ink)));
        }
        check("mixed-clips", 64, &|l| {
            let round = BoxShape::round(r.rounded);
            l.push(ID, Item::PushClip(ClipShape::RoundedRect(round)));
            l.push(rotation, Item::PushClip(ClipShape::RoundedRect(r)));
            l.push(ID, Item::Rect(CANVAS, ink));
            l.push(ID, Item::PopClip);
            l.push(ID, Item::PopClip);
        });
        check("opacity", 32, &|l| {
            l.push(ID, Item::PushClip(ClipShape::RoundedRect(r)));
            l.push(
                ID,
                Item::PushOpacity {
                    alpha: 0.5,
                    bounds: PANEL,
                },
            );
            l.push(ID, Item::Rect(CANVAS, Color::WHITE));
            l.push(ID, Item::Rect(PANEL, Color::BLACK));
            l.push(ID, Item::PopOpacity);
            l.push(ID, Item::PopClip);
        });
    } else {
        check("order", 0, &|l| {
            l.push(ID, Item::Rect(CANVAS, ink));
            l.push(ID, Item::Rect(PANEL, Color::WHITE));
            l.push(ID, Item::Rect(Rect::new(8., 8., 28., 32.), Color::BLACK));
        });
        check("blend", 0, &|l| {
            l.push(ID, Item::Rect(CANVAS, Color::from_rgb8(20, 40, 80)));
            l.push(ID, Item::Rect(PANEL, Color::from_rgba8(200, 100, 50, 128)));
        });
        check("rotated", 32, &|l| l.push(rotation, Item::Rect(PANEL, ink)));
        check("line", 32, &|l| {
            l.push(ID, Item::Line(Line::new((4., 16.), (56., 37.)), 2., ink))
        });
        check("fillets", 48, &|l| {
            let tint = Color::from_rgba8(90, 120, 210, 140);
            l.push(ID, Item::Fillet(Rect::new(8., 8., 20., 20.), 0, tint));
            l.push(ID, Item::Fillet(Rect::new(40., 8., 52., 20.), 1, tint));
            l.push(ID, Item::Fillet(Rect::new(40., 40., 52., 52.), 2, tint));
            l.push(ID, Item::Fillet(Rect::new(8., 40., 20., 52.), 3, tint));
        });
        check("rect-clips", 0, &|l| {
            l.push(ID, Item::PushClip(ClipShape::Rect(PANEL)));
            l.push(
                Affine::translate((4., -5.)),
                Item::PushClip(ClipShape::Rect(PANEL)),
            );
            l.push(ID, Item::Rect(CANVAS, ink));
            l.push(ID, Item::PopClip);
            l.push(ID, Item::PopClip);
        });
    }
    check("r9", 64, &|l| l.push(ID, Item::RoundedRect(r, ink)));
    check("asymmetric", 64, &|l| {
        l.push(
            ID,
            Item::RoundedRect(
                BoxShape::new(
                    PANEL.to_rounded_rect(RoundedRectRadii::new(0., 3., 80., 9.)),
                    corners,
                ),
                ink,
            ),
        )
    });
    check("gradient", 64, &|l| {
        l.gradients.push((r, (ink, Color::WHITE, 37)));
        l.push(ID, Item::LinearGradient(0));
    });
    // Vello flattens the two hairline contours independently. Bound their
    // combined error here and check actual area separately by supersampling.
    let hairline_max = if r.is_continuous() { 128 } else { 112 };
    for (name, max, widths, colors) in [
        ("hairline", hairline_max, [0.5; 4], [ink; 4]),
        (
            "border",
            72,
            [3., 6., 4., 2.],
            [
                ink,
                Color::WHITE,
                Color::BLACK,
                Color::from_rgb8(199, 42, 91),
            ],
        ),
    ] {
        check(name, max, &|l| {
            l.borders.push(Border {
                shape: r,
                widths,
                colors,
            });
            l.push(ID, Item::Border(0));
        });
    }
    for inset in [-4., 1.] {
        check(if inset < 0. { "out-ring" } else { "in-ring" }, 64, &|l| {
            l.rings.push(Ring {
                shape: r,
                width: 2.,
                inset,
                color: ink,
            });
            l.push(ID, Item::Ring(0));
        });
    }
    // Vello's inset Gaussian clips to the round receiver in addition to the
    // Continuous path. Their shared arc gets AA twice, unlike the GPU.
    let inset_max = if r.is_continuous() { 96 } else { 64 };
    for (name, kind, blur, max) in [
        ("out-sharp", BoxShadowKind::Outset, 0., 64),
        ("out-blur", BoxShadowKind::Outset, 6., 64),
        ("in-sharp", BoxShadowKind::Inset, 0., 64),
        ("in-blur", BoxShadowKind::Inset, 6., inset_max),
        ("unclipped-sharp", BoxShadowKind::OutsetUnclipped, 0., 64),
        ("unclipped-blur", BoxShadowKind::OutsetUnclipped, 6., 64),
    ] {
        check(name, max, &|l| {
            l.shadows.push(BoxShadow {
                shape: r,
                kind,
                layer: ShadowLayer {
                    offset: Vec2::new(2., 3.),
                    blur,
                    spread: 1.,
                    inset: kind == BoxShadowKind::Inset,
                    color: ink,
                },
            });
            l.push(ID, Item::BoxShadow(0));
        });
    }
    check("rounded-clips", 64, &|l| {
        l.push(ID, Item::PushClip(ClipShape::RoundedRect(r)));
        l.push(
            Affine::translate((4., -5.)),
            Item::PushClip(ClipShape::RoundedRect(r)),
        );
        l.push(rotation, Item::PushClip(ClipShape::Rect(PANEL)));
        l.push(
            Affine::translate((-5., 2.)),
            Item::PushClip(ClipShape::RoundedRect(r)),
        );
        l.push(ID, Item::Rect(CANVAS, ink));
        for _ in 0..4 {
            l.push(ID, Item::PopClip);
        }
    });
    assert!(failures.is_empty(), "{failures:?}");
}

use crate::app::{
    Kind, Scene,
    paint::{Painter, fixtures::node},
};

fn compare(
    handle: &DeviceHandle,
    pipeline: &mut Pipeline,
    list: &mut PaintList,
    size: (u32, u32),
    name: &str,
) -> Vec<u8> {
    let previous = std::mem::replace(&mut pipeline.resources.raw_glyph_alpha, true);
    let gpu = offscreen(handle, pipeline, list, size);
    pipeline.resources.raw_glyph_alpha = previous;
    let mut cpu = Vec::new();
    let mut renderer = VelloCpuImageRenderer::new(size.0, size.1);
    renderer.set_glyph_caching(false);
    renderer.render_to_vec(|target| list.lower_to(target), &mut cpu);
    assert_eq!(cpu.len(), gpu.len());
    let mut channels = 0;
    let mut sum = 0u64;
    let mut worst = 0;
    for (x, y) in gpu.iter().zip(&cpu) {
        let d = x.abs_diff(*y);
        sum += u64::from(d);
        worst = worst.max(d);
        channels += usize::from(d > 0);
    }
    let pixels = gpu
        .chunks_exact(4)
        .zip(cpu.chunks_exact(4))
        .filter(|(a, b)| a != b)
        .count();
    eprintln!("{name} {size:?} pixels={pixels} channels={channels} max={worst} sum={sum}");
    assert!(sum < cpu.len() as u64, "{name} mean channel error >= 1");
    gpu
}

#[test]
fn surface_resources_restart_per_tile_and_replay_without_preparation() -> anyhow::Result<()> {
    use glui_runtime_core::{
        Session, Viewport,
        app::input::surface_fixture::{Probe, surface_package},
    };
    let Some((handle, mut pipeline)) = setup() else {
        return Ok(());
    };
    let probe = Probe::default();
    probe.0.lock().unwrap().draw = true;
    let mut package = surface_package();
    package.template.styles[1]
        .property(Default::default(), "opacity", [80, 0, 0, 0])
        .unwrap();
    let mut label = package.template.subs[0].sites[0].clone();
    label.parent = Some(0);
    if let glui_bytecode::Content::Element { kind, text, .. } = &mut label.content {
        *kind = Kind::Text;
        *text = "ordinary".into();
    }
    let mut raster = package.template.subs[0].sites[0].clone();
    raster.parent = Some(0);
    let mut style = glui_bytecode::Style::default();
    for field in ["width", "height"] {
        style
            .property(Default::default(), field, [12, 0, 0, 0])
            .unwrap();
    }
    package.template.styles.push(style);
    if let glui_bytecode::Content::Element { style, .. } = &mut raster.content {
        *style = 2
    }
    use base64::{Engine, engine::general_purpose::STANDARD};
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(2, 2, image::Rgba([20u8, 160, 40, 255]))
        .write_to(&mut png, image::ImageFormat::Png)?;
    raster.modifiers.push(glui_bytecode::Modifier::Attr(
        glui_bytecode::AttrSource::Static {
            key: "image".into(),
            value: format!(
                "data:image/png;base64,{}",
                STANDARD.encode(png.into_inner())
            ),
        },
    ));
    package.template.subs[0].sites.extend([label, raster]);
    let mut session = Session::stage_with_surfaces(
        package,
        Viewport {
            size: (96, 96),
            scale: 1.,
        },
        probe.catalog(),
    )?;
    session.activate()?;
    session.drain_actions();
    let mut list = PaintList::default();
    let limit = std::time::Instant::now() + std::time::Duration::from_secs(3);
    loop {
        session.pump(std::time::Instant::now())?;
        session.prepare_frame()?.record_into(&mut list);
        if list.census().images == 2 {
            break;
        }
        assert!(
            std::time::Instant::now() < limit,
            "ordinary raster did not load"
        );
        std::thread::yield_now();
    }
    let frame = session.prepare_frame()?;
    assert!(list.census().runs >= 2);
    let full = offscreen(&handle, &mut pipeline, &mut list, (96, 96));
    pipeline.resources.layers.tile_limit = Some(32);
    let tiled = offscreen(&handle, &mut pipeline, &mut list, (96, 96));
    assert!(full == tiled);
    let mut fallback = VelloCpuImageRenderer::new(96, 96);
    fallback.render_to_vec(|target| frame.paint_into(target), &mut Vec::new());
    assert_eq!(probe.0.lock().unwrap().prepares, 1);
    Ok(())
}

#[test]
fn isolated_groups_preserve_overlap_and_parent_clip() {
    let Some((handle, mut pipeline)) = setup() else {
        return;
    };
    for nested in [false, true] {
        let mut list = PaintList::default();
        list.viewport = CANVAS;
        list.push(
            ID,
            Item::PushClip(ClipShape::RoundedRect(BoxShape::round(
                PANEL.to_rounded_rect(8.),
            ))),
        );
        list.push(
            ID,
            Item::PushOpacity {
                alpha: 0.5,
                bounds: PANEL,
            },
        );
        list.push(ID, Item::Rect(CANVAS, Color::from_rgb8(255, 0, 0)));
        if nested {
            list.push(
                ID,
                Item::PushOpacity {
                    alpha: 0.5,
                    bounds: Rect::new(18., 20., 49., 45.),
                },
            );
        }
        list.push(ID, Item::Rect(Rect::new(20., 22., 44., 42.), Color::BLACK));
        list.push(
            ID,
            Item::Rect(Rect::new(24., 24., 48., 44.), Color::from_rgb8(0, 0, 255)),
        );
        if nested {
            list.push(ID, Item::PopOpacity);
        }
        list.push(ID, Item::PopOpacity);
        list.push(ID, Item::PopClip);
        let gpu = compare(&handle, &mut pipeline, &mut list, (64, 64), "opacity");
        let i = (32 * 64 + 32) * 4;
        assert_eq!(
            &gpu[i..i + 4],
            if nested {
                &[64, 0, 64, 128]
            } else {
                &[0, 0, 128, 128]
            }
        );
        assert_eq!(gpu[(14 * 64 + 12) * 4 + 3], 0);
    }
}

fn paint(
    painter: &mut Painter,
    scene: &Scene,
    size: (u32, u32),
    scale: f64,
    focus: Option<u64>,
) -> PaintList {
    let mut list = PaintList::default();
    painter.paint_list(scene, &mut list, size, scale, None, focus, None);
    list
}

#[test]
fn positioned_text_and_editor_at_fractional_scales() {
    let Some((handle, mut pipeline)) = setup() else {
        return;
    };
    let mut scene = Scene::default();
    scene.nodes.push(node(1, Kind::Column, None, &[]));
    for (i, weight) in [400, 600, 700].into_iter().enumerate() {
        let mut label = node(
            2 + i as u64,
            Kind::Text,
            Some(0),
            &[
                ("weight", weight),
                ("text_size", 14 + i as i64 * 3),
                ("italic", i as i64 % 2),
                ("width", 175),
                ("height", 32),
                ("radius", 12),
                ("overflow", 1),
            ],
        );
        label.text = "Abg 中文 שלום".into();
        label.attrs.extra_mut().font = "Adwaita Sans, sans-serif".into();
        scene.nodes.push(label);
    }
    let mut rich = node(5, Kind::Text, Some(0), &[("width", 180), ("height", 32)]);
    rich.text = "Bold italic".into();
    rich.attrs.extra_mut().spans = "v1;5,b,u,@accent;6,i,s,@danger".into();
    let mut input = node(6, Kind::Input, Some(0), &[("width", 180), ("height", 36)]);
    input.text = "selection".into();
    scene.nodes.extend([rich, input]);
    scene.reindex();
    let mut painter = Painter::default();
    painter.set_focus(Some(6));
    for scale in [1., 1.25, 1.5, 1.75, 2.] {
        for caret in [1, 6] {
            painter.set_selection(6, 1, caret);
            let size = ((200. * scale) as u32, (180. * scale) as u32);
            let mut list = paint(&mut painter, &scene, size, scale, Some(6));
            assert!(list.items.iter().any(|i| matches!(i, Item::Line(..))));
            compare(
                &handle,
                &mut pipeline,
                &mut list,
                size,
                &format!("text {scale} caret={caret}"),
            );
        }
    }
    assert_eq!(pipeline.resources.atlas.bytes(true), 1 << 20);
    assert_eq!(pipeline.resources.atlas.bytes(false), 0);
}

#[test]
fn tiny_and_large_glyphs_match_vello_cpu() {
    let Some((handle, mut pipeline)) = setup() else {
        return;
    };
    for font_size in [8, 96] {
        let mut label = node(2, Kind::Text, Some(0), &[("text_size", font_size)]);
        label.text = "Ag".into();
        let mut scene = Scene {
            nodes: vec![node(1, Kind::Column, None, &[]), label],
            ..Default::default()
        };
        scene.reindex();
        let size = (font_size as u32 * 2, font_size as u32 * 2);
        let mut list = paint(&mut Painter::default(), &scene, size, 1., None);
        let pixels = compare(
            &handle,
            &mut pipeline,
            &mut list,
            size,
            &format!("{font_size}px"),
        );
        assert!(pixels.chunks_exact(4).any(|p| p != &pixels[..4]));
    }
}

#[test]
fn color_glyphs_keep_their_ink() {
    let Some((handle, mut pipeline)) = setup() else {
        return;
    };
    let mut label = node(2, Kind::Text, Some(0), &[("text_size", 36)]);
    let family = "Noto Color Emoji";
    if parley::FontContext::default()
        .collection
        .family_id(family)
        .is_none()
    {
        eprintln!("no {family} font installed");
        return;
    }
    label.attrs.extra_mut().font = family.into();
    label.text = "\u{1f600}".into();
    let mut scene = Scene {
        nodes: vec![node(1, Kind::Column, None, &[]), label],
        ..Default::default()
    };
    scene.reindex();
    let mut list = paint(&mut Painter::default(), &scene, (64, 64), 1., None);
    let gpu = compare(&handle, &mut pipeline, &mut list, (64, 64), "color glyph");
    let color = gpu.chunks_exact(4).any(|p| p[0].abs_diff(p[2]) > 60);
    assert!(color);
    assert_eq!(pipeline.resources.atlas.bytes(false), 1 << 20);
}

#[test]
fn rounded_raster_and_svg() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let Some((handle, mut pipeline)) = setup() else {
        return;
    };
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(16, 8, image::Rgba([220u8, 80, 20, 160]))
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let svg=br#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><circle fill="red" cx="8" cy="8" r="8"/></svg>"#;
    for (mime, data) in [
        ("png", png.get_ref().as_slice()),
        ("svg+xml", svg.as_slice()),
    ] {
        let mut image = node(
            2,
            Kind::Column,
            Some(0),
            &[
                ("width", 48),
                ("height", 48),
                ("radius", 18),
                ("overflow", 1),
            ],
        );
        image.attrs.extra_mut().image =
            format!("data:image/{mime};base64,{}", STANDARD.encode(data));
        let mut scene = Scene {
            nodes: vec![node(1, Kind::Column, None, &[]), image],
            ..Default::default()
        };
        scene.reindex();
        let mut painter = Painter::default();
        painter.prepare(&scene, (64, 64), 1.);
        let deadline = crate::time::Instant::now() + crate::time::Duration::from_secs(5);
        while painter.asset_deadline().is_some() {
            assert!(crate::time::Instant::now() < deadline);
            painter.poll_assets();
            std::thread::yield_now();
        }
        let mut list = paint(&mut painter, &scene, (64, 64), 1., None);
        assert!(list.items.iter().any(|i| matches!(i, Item::Image(_))));
        let gpu = compare(&handle, &mut pipeline, &mut list, (64, 64), mime);
        assert_ne!(&gpu[(24 * 64 + 24) * 4..(24 * 64 + 25) * 4], &gpu[..4]);
    }
}

#[test]
fn eviction_keeps_previously_encoded_glyphs_intact() {
    let Some((handle, mut pipeline)) = setup() else {
        return;
    };
    let mut label = node(
        2,
        Kind::Text,
        Some(0),
        &[("text_size", 90), ("width", 1024), ("height", 150)],
    );
    label.text = "WMQBXAHKYZ".into();
    let mut scene = Scene {
        nodes: vec![node(1, Kind::Column, None, &[]), label],
        ..Default::default()
    };
    scene.reindex();
    let mut list = paint(&mut Painter::default(), &scene, (1024, 150), 1., None);
    let mut reference = Pipeline::new(&handle.device, Format::Rgba8Unorm);
    reference.resources.atlas.per_glyph = true;
    pipeline.resources.raw_glyph_alpha = true;
    reference.resources.raw_glyph_alpha = true;
    let size = (1024, 150);
    let cold = offscreen(&handle, &mut pipeline, &mut list, size);
    assert_eq!(pipeline.resources.atlas.uploads, 1);
    assert_eq!(cold, offscreen(&handle, &mut reference, &mut list, size));
    assert!(reference.resources.atlas.uploads > 1);
    assert_eq!(cold, offscreen(&handle, &mut pipeline, &mut list, size));
    assert_eq!(pipeline.resources.atlas.uploads, 0);
    assert_eq!(pipeline.uploaded_bytes, 0);
    let run = list
        .items
        .iter()
        .copied()
        .find(|i| matches!(i, Item::GlyphRun(_)))
        .unwrap();
    for i in 1..=128 {
        list.push(Affine::scale(1. + f64::from(i) / 1000.), run);
    }
    let first = compare(&handle, &mut pipeline, &mut list, (1024, 150), "eviction");
    assert!(pipeline.resources.atlas.resets > 0);
    assert_eq!(first, offscreen(&handle, &mut reference, &mut list, size));
    assert_eq!(pipeline.resources.atlas.bytes(true), 4 << 20);
    assert_eq!(
        first,
        offscreen(&handle, &mut pipeline, &mut list, (1024, 150))
    );
}

#[test]
fn macos_glyph_gamma_enhances_dark_mode_and_preserves_opaque_extremes() {
    let Some((handle, mut pipeline)) = setup() else {
        return;
    };
    let mut render = |bg: i64, fg: i64, raw: bool| {
        let mut label = node(
            2,
            Kind::Text,
            Some(0),
            &[
                ("text_size", 14),
                ("text_color", fg),
                ("width", 160),
                ("height", 32),
            ],
        );
        label.text = "Plain text 2026".into();
        let mut scene = Scene {
            nodes: vec![node(1, Kind::Column, None, &[("background", bg)]), label],
            ..Default::default()
        };
        scene.reindex();
        let mut list = paint(&mut Painter::default(), &scene, (280, 56), 1.75, None);
        pipeline.resources.raw_glyph_alpha = raw;
        let pixels = offscreen(&handle, &mut pipeline, &mut list, (280, 56));
        pipeline.resources.raw_glyph_alpha = false;
        pixels
    };

    // Dark mode (#FAFAFA on #0A0A0A): gamma-1.8 boosts AA stroke brightness over raw sRGB.
    let dark_gamma = render(0x0A0A0A, 0xFAFAFA, false);
    let dark_raw = render(0x0A0A0A, 0xFAFAFA, true);
    let luma_sum = |buf: &[u8]| -> u64 { buf.chunks_exact(4).map(|p| u64::from(p[0])).sum() };
    assert!(
        luma_sum(&dark_gamma) > luma_sum(&dark_raw),
        "expected gamma-1.8 dark mode text to be brighter than raw sRGB"
    );
    // Background pixels remain exact #0A0A0A (zero bleed).
    assert_eq!(&dark_gamma[..4], &[10, 10, 10, 255]);

    // Light mode (#0A0A0A on #FFFFFF): gamma-1.8 + contrast keeps clean edges and exact solid core.
    let light_gamma = render(0xFFFFFF, 0x0A0A0A, false);
    assert_eq!(&light_gamma[..4], &[255, 255, 255, 255]);
    assert!(
        light_gamma.chunks_exact(4).any(|p| p[0] <= 12),
        "expected solid dark core pixels in light mode"
    );
    // Light and dark mode total ink density should stay closely balanced.
    let dark_ink: f64 = dark_gamma
        .chunks_exact(4)
        .map(|p| f64::from(p[0].saturating_sub(10)) / 240.0)
        .sum();
    let light_ink: f64 = light_gamma
        .chunks_exact(4)
        .map(|p| f64::from(255u8.saturating_sub(p[0])) / 245.0)
        .sum();
    let ratio = light_ink / dark_ink;
    assert!(
        (0.75..=1.35).contains(&ratio),
        "light/dark optical ink balance out of range: light={light_ink:.1} dark={dark_ink:.1} ratio={ratio:.2}"
    );
}

const CURVES: &str = "v1 stretch 32 32
clip nonzero M 0 0 L 32 0 L 32 32 L 0 30 Z
clip evenodd M 0 0 L 32 0 L 32 32 L 0 32 Z M 12 12 L 20 12 L 16 20 Z
fill nonzero linear 0 0 32 0 3 0 4278190335 0.5 16711935 1 65535 M 0 0 L 32 0 L 32 32 L 0 32 Z
fill evenodd radial 16 16 15 3 0 4294967295 0.5 255 1 0 M 2 2 L 30 2 L 30 30 L 2 30 Z M 8 8 L 16 8 L 8 16 Z
stroke 2 round round solid 4294967295 M 0 30 Q 8 0 16 16 C 20 32 26 32 32 2
end
end";

fn vector(list: &mut PaintList, source: VectorSource, bounds: Rect, t: Affine, scale: f64) {
    list.push(t, Item::Vector(list.vectors.len()));
    list.vectors.push(Vector {
        bounds,
        scale,
        source,
    });
}

fn canvas(list: &mut PaintList, source: &str, hash: u64, bounds: Rect, t: Affine) {
    let start = list.sources.len();
    list.sources.push_str(source);
    vector(
        list,
        VectorSource::Canvas {
            source: start..list.sources.len(),
            hash,
        },
        bounds,
        t,
        1.,
    );
}

#[test]
fn vector_layers_and_translation_reuse() {
    let Some((handle, mut pipeline)) = setup() else {
        return;
    };
    crate::app::canvas::validate(CURVES).unwrap();
    for n in 0..4 {
        let mut list = PaintList::default();
        let offset = Vec2::new(5. * n as f64, 3. * n as f64);
        let t = Affine::translate((0.25, 0.5));
        let panel = Rect::new(4., 4., 83., 76.) + offset;
        list.push(
            ID,
            Item::PushClip(ClipShape::RoundedRect(BoxShape::round(
                panel.to_rounded_rect(16.),
            ))),
        );
        list.push(
            ID,
            Item::PushOpacity {
                alpha: 0.75,
                bounds: panel,
            },
        );
        canvas(
            &mut list,
            CURVES,
            1,
            Rect::new(2., 2., 66., 66.) + offset,
            t,
        );
        list.push(
            ID,
            Item::Rect(Rect::new(40., 30., 78., 57.) + offset, Color::BLACK),
        );
        for (i, name) in ["check", "chevron_right", "warning", "image"]
            .into_iter()
            .enumerate()
        {
            let x = 5. + (i % 2) as f64 * 42.;
            let y = 4. + (i / 2) as f64 * 38.;
            vector(
                &mut list,
                VectorSource::Icon(name, Color::from_rgba8(255, 160, 64, 210)),
                Rect::new(x, y, x + 36., y + 36.),
                Affine::translate(offset) * t,
                1.,
            );
        }
        list.push(ID, Item::PopOpacity);
        list.push(ID, Item::PopClip);
        let pixels = compare(
            &handle,
            &mut pipeline,
            &mut list,
            (104, 96),
            "translated islands",
        );
        assert_eq!(pipeline.resources.vectors.rasterizations, 5);
        assert_eq!(&pixels[..4], &[0; 4]);
        assert!(pixels.chunks_exact(4).any(|p| p[3] > 100));
    }
}

#[test]
fn vector_invalidation_and_collision() {
    let Some((handle, mut pipeline)) = setup() else {
        return;
    };
    let mut list = PaintList::default();
    for (color, scale, t, bounds) in [
        (Color::WHITE, 1., ID, PANEL),
        (Color::BLACK, 1., ID, PANEL),
        (Color::BLACK, 2., ID, PANEL),
        (Color::BLACK, 2., Affine::rotate(0.1), PANEL),
        (Color::BLACK, 2., ID, CANVAS),
        (Color::BLACK, 2., Affine::translate((0.5, 0.)), CANVAS),
    ] {
        vector(
            &mut list,
            VectorSource::Icon("check", color),
            bounds,
            t,
            scale,
        );
        compare(&handle, &mut pipeline, &mut list, (64, 64), "icon mutation");
        assert_eq!(
            pipeline.resources.vectors.rasterizations,
            list.vectors.len()
        );
    }
    let mut list = PaintList::default();
    canvas(&mut list, CURVES, 1, PANEL, ID);
    let red = "v1 logical\nfill nonzero solid 4278190335 M 0 0 L 40 0 L 40 36 L 0 36 Z";
    canvas(&mut list, red, 1, PANEL, ID);
    let pixels = compare(
        &handle,
        &mut pipeline,
        &mut list,
        (64, 64),
        "hash collision",
    );
    assert_eq!(&pixels[32 * 65 * 4..][..4], &[255, 0, 0, 255]);
    assert_eq!(pipeline.resources.vectors.rasterizations, 8);
}

#[test]
fn vector_budget_pinning_idle_and_visible_spill() {
    let Some((handle, mut pipeline)) = setup() else {
        return;
    };
    let bounds = Rect::new(0., 0., 2048., 2048.);
    let red = "v1 logical\nfill nonzero solid 4278190335 M 0 0 L 200 0 L 200 64 L 0 64 Z";
    let blue = "v1 logical\nfill nonzero solid 65535 M 200 0 L 320 0 L 320 64 L 200 64 Z";
    let mut list = PaintList::default();
    canvas(&mut list, red, 1, bounds, ID);
    canvas(&mut list, blue, 2, bounds, ID);
    canvas(&mut list, red, 1, bounds, ID);
    compare(
        &handle,
        &mut pipeline,
        &mut list,
        (320, 64),
        "pinned and spilled",
    );
    assert_eq!(pipeline.resources.vectors.rasterizations, 3);
    for (index, source) in [blue, red].into_iter().enumerate() {
        let mut list = PaintList::default();
        canvas(&mut list, source, 2 - index as u64, bounds, ID);
        compare(&handle, &mut pipeline, &mut list, (320, 64), "evicted");
        assert_eq!(pipeline.resources.vectors.rasterizations, 4 + index);
        assert!(pipeline.resources.vectors.bytes <= 32 << 20);
    }
    pipeline.resources.vectors.begin(124);
    assert_eq!(pipeline.resources.vectors.bytes, 0);
    let mut list = PaintList::default();
    canvas(&mut list, red, 1, Rect::new(0., 0., 100000., 100000.), ID);
    compare(&handle, &mut pipeline, &mut list, (320, 64), "oversized");
    assert_eq!(pipeline.resources.vectors.rasterizations, 7);
    assert_eq!(pipeline.resources.vectors.bytes, 0);
}

#[test]
#[ignore = "requires GLUI_BENCH_NATIVE pointing at frozen packages"]
fn frozen_gui_parity() -> anyhow::Result<()> {
    use crate::app::{
        App, Effects, smoke,
        window::input::{Input, activate},
    };
    let (handle, mut pipeline) = setup().unwrap();
    let root = std::path::PathBuf::from(std::env::var_os("GLUI_BENCH_NATIVE").unwrap());
    let examples = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../build");
    for name in ["app_1000", "list_10000", "showcase", "editor", "canvas"] {
        let dir = if name.ends_with('0') {
            &root
        } else {
            &examples
        };
        let bytes = std::fs::read(dir.join(format!("{name}.glui")))?;
        let package = glui_bytecode::Package::decode(&bytes).map_err(anyhow::Error::msg)?;
        let dir = tempfile::tempdir()?;
        let effects = Effects::at(&package.namespace, dir.path())?;
        let mut app = App::new(package, None, 1, effects, "main", None)?;
        let mut input = Input::headless();
        for page in if name == "app_1000" {
            &["Overview", "Messages", "Export Menu"][..]
        } else {
            std::slice::from_ref(&name)
        } {
            if matches!(*page, "Messages" | "Export Menu") {
                let button = if *page == "Messages" {
                    "Messages"
                } else {
                    "Export"
                };
                let id = app
                    .scene
                    .nodes
                    .iter()
                    .find(|n| n.text == button)
                    .unwrap()
                    .id;
                activate(&mut app, id, "click", "")?;
            }
            smoke::settled(&mut app, &mut input, false)?;
            let mut list = paint(&mut app.painter, &app.scene, app.size, 1., None);
            assert!(list.items.iter().any(|i| matches!(i, Item::GlyphRun(_))));
            let icons = list
                .vectors
                .iter()
                .filter(|v| matches!(v.source, VectorSource::Icon(..)))
                .count();
            let canvases = list.vectors.len() - icons;
            if *page == "Export Menu" {
                assert!(app.scene.nodes.iter().any(|n| n.text == "Export CSV"));
            }
            let draws: usize = list
                .vectors
                .iter()
                .map(|v| match &v.source {
                    VectorSource::Icon(..) => 0,
                    VectorSource::Canvas { source, .. } => list.sources[source.clone()]
                        .lines()
                        .filter(|line| {
                            matches!(
                                line.split_ascii_whitespace().next(),
                                Some("fill" | "stroke")
                            )
                        })
                        .count(),
                })
                .sum();
            let before = pipeline.resources.vectors.rasterizations;
            compare(&handle, &mut pipeline, &mut list, app.size, page);
            let misses = pipeline.resources.vectors.rasterizations - before;
            eprintln!(
                "{page} icons={icons} canvases={canvases} canvas_draws={draws} rasterizations={misses}"
            );
        }
    }
    Ok(())
}
