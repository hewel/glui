use super::*;
use crate::app::{
    paint::list::{Border, BoxShadow, ClipShape, PaintItem as Item, Ring},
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
    batches.lower(&list, (64, 64));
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

fn offscreen(handle: &DeviceHandle, pipeline: &mut Pipeline, list: &PaintList) -> Vec<u8> {
    let device = &handle.device;
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("GUI parity"),
        size: wgpu::Extent3d {
            width: SIZE,
            height: SIZE,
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
        size: (SIZE * SIZE * 4).into(),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut batches = Batches::default();
    batches.lower(list, (SIZE, SIZE));
    let mut encoder = pipeline.encode(
        device,
        &handle.queue,
        &texture.create_view(&Default::default()),
        (SIZE, SIZE),
        list.clear.unwrap_or(Color::TRANSPARENT),
        &batches,
    );
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &readback,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(SIZE * 4),
                rows_per_image: None,
            },
        },
        texture.size(),
    );
    handle.queue.submit([encoder.finish()]);
    let slice = readback.slice(..);
    slice.map_async(wgpu::MapMode::Read, |result| result.unwrap());
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    slice.get_mapped_range().unwrap().to_vec()
}

#[test]
fn geometry_matches_vello_cpu() {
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
        let gpu = offscreen(&handle, &mut pipeline, &list);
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
        eprintln!("{name}: flat={flat} max={worst} at {location:?} changed={changed} sum={total}");
        // Vello flattens each arc independently. The two contours of a
        // hairline can therefore differ by more than a single arc's tolerance.
        if flat != 0 || worst > max || total > SIZE as usize * SIZE as usize * 3 / 2 {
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
        if name == "hairline" {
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
    let r = PANEL.to_rounded_rect(9.);
    check("order", 0, &|l| {
        l.push(ID, Item::Rect(CANVAS, ink));
        l.push(ID, Item::Rect(PANEL, Color::WHITE));
        l.push(ID, Item::Rect(Rect::new(8., 8., 28., 32.), Color::BLACK));
    });
    check("blend", 0, &|l| {
        l.push(ID, Item::Rect(CANVAS, Color::from_rgb8(20, 40, 80)));
        l.push(ID, Item::Rect(PANEL, Color::from_rgba8(200, 100, 50, 128)));
    });
    check("round", 64, &|l| l.push(ID, Item::RoundedRect(r, ink)));
    check("asymmetric", 64, &|l| {
        l.push(
            ID,
            Item::RoundedRect(
                PANEL.to_rounded_rect(RoundedRectRadii::new(0., 3., 80., 9.)),
                ink,
            ),
        )
    });
    let rotation = Affine::rotate_about(0.31, PANEL.center());
    check("rotated", 32, &|l| l.push(rotation, Item::Rect(PANEL, ink)));
    check("gradient", 64, &|l| {
        l.gradients.push((r, (ink, Color::WHITE, 37)));
        l.push(ID, Item::LinearGradient(0));
    });
    for (name, widths, colors) in [
        ("hairline", [0.5; 4], [ink; 4]),
        (
            "border",
            [3., 6., 4., 2.],
            [
                ink,
                Color::WHITE,
                Color::BLACK,
                Color::from_rgb8(199, 42, 91),
            ],
        ),
    ] {
        check(name, if name == "hairline" { 112 } else { 72 }, &|l| {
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
    check("line", 32, &|l| {
        l.push(ID, Item::Line(Line::new((4., 16.), (56., 37.)), 2., ink))
    });
    for (name, kind, blur) in [
        ("out-sharp", BoxShadowKind::Outset, 0.),
        ("out-blur", BoxShadowKind::Outset, 6.),
        ("in-sharp", BoxShadowKind::Inset, 0.),
        ("in-blur", BoxShadowKind::Inset, 6.),
    ] {
        check(name, 64, &|l| {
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
    check("rounded-clips", 64, &|l| {
        l.push(ID, Item::PushClip(ClipShape::RoundedRect(r)));
        l.push(
            Affine::translate((4., -5.)),
            Item::PushClip(ClipShape::RoundedRect(r)),
        );
        l.push(rotation, Item::PushClip(ClipShape::Rect(PANEL)));
        l.push(ID, Item::Rect(CANVAS, ink));
        for _ in 0..3 {
            l.push(ID, Item::PopClip);
        }
    });
    assert!(failures.is_empty(), "{failures:?}");
}
