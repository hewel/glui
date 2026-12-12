use super::*;
use vello::kurbo::{Affine, Rect};
use vello::peniko::{BlendMode, Color, Fill, Gradient, ImageAlphaType, ImageData, ImageFormat};
use vello::{AaConfig, Renderer, RendererOptions};

fn pixels(device: &Device, queue: &Queue, view: &TextureView) -> Result<Vec<u8>> {
    let size = view.texture().size();
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: u64::from(size.width * size.height * 4),
        usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        view.texture().as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                bytes_per_row: Some(size.width * 4),
                ..Default::default()
            },
        },
        size,
    );
    queue.submit([encoder.finish()]);
    buffer.map_async(wgpu::MapMode::Read, .., |result| result.unwrap());
    device.poll(wgpu::PollType::wait_indefinitely())?;
    let pixels = buffer.get_mapped_range(..)?.to_vec();
    buffer.unmap();
    Ok(pixels)
}

#[test]
#[ignore = "requires a compute-capable wgpu adapter"]
fn overflow_then_resize_matches_stock_vello() -> Result<()> {
    let instance =
        wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    let adapter = pollster::block_on(instance.request_adapter(&Default::default()))?;
    let (device, queue) = pollster::block_on(adapter.request_device(&Default::default()))?;
    let mut renderer = SceneRenderer::new(&device)?;
    let mut reference = Renderer::new(
        &device,
        RendererOptions {
            antialiasing_support: [AaConfig::Msaa16].into_iter().collect(),
            num_init_threads: std::num::NonZeroUsize::new(1),
            ..Default::default()
        },
    )?;
    let mut scene = Scene::new();
    let rect = Rect::new(0.5, 0.5, 255.5, 255.5);
    let gradient =
        Gradient::new_linear((0., 0.), (256., 256.)).with_stops([Color::BLACK, Color::WHITE]);
    // Much more coverage than the initial tile budget, followed by enough
    // overlapping commands to require multiple PTCL chunks in the same tile.
    for _ in 0..48 {
        scene.fill(Fill::NonZero, Affine::IDENTITY, &gradient, None, &rect);
    }
    for _ in 0..8 {
        scene.push_layer(
            Fill::NonZero,
            BlendMode::default(),
            0.9,
            Affine::IDENTITY,
            &rect,
        );
    }
    scene.fill(Fill::NonZero, Affine::IDENTITY, Color::BLACK, None, &rect);
    for _ in 0..8 {
        scene.pop_layer();
    }
    let image = ImageData {
        data: vec![240, 64, 20, 255].into(),
        format: ImageFormat::Rgba8,
        alpha_type: ImageAlphaType::Alpha,
        width: 1,
        height: 1,
    };
    // Start without an atlas upload, then add an image and reuse it after
    // resizing. An empty sampler must not masquerade as a populated atlas.
    for (width, height) in [(256, 256), (192, 160), (128, 73), (64, 64)] {
        match width {
            192 => scene.draw_image(&image, Affine::scale(32.)),
            64 => scene.reset(),
            _ => {}
        }
        let params = RenderParams {
            width,
            height,
            base_color: Color::WHITE,
            antialiasing_method: AaConfig::Msaa16,
        };
        let target = || {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: None,
                    size: wgpu::Extent3d {
                        width,
                        height,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::COPY_SRC,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        };
        let expected = target();
        reference.render_to_texture(&device, &queue, &scene, &expected, &params)?;
        let actual = target();
        let mut attempts = 0;
        renderer.render(&device, &queue, &scene, &actual, &params, |_| attempts += 1)?;
        if width == 256 {
            assert!(
                attempts > 1,
                "the stress scene must exercise overflow recovery"
            );
        } else {
            assert_eq!(attempts, 1, "smaller frames should reuse the grown buffers");
        }
        let expected = pixels(&device, &queue, &expected)?;
        let actual = pixels(&device, &queue, &actual)?;
        assert_eq!(
            actual.iter().zip(&expected).position(|(a, b)| a != b),
            None,
            "first different byte at {width}x{height}"
        );
    }
    Ok(())
}
