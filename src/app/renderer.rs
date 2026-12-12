use std::{num::NonZeroU32, ops::Range, sync::Arc};

use anyhow::{Result, anyhow, ensure};
use anyrender::{ImageRenderer, PaintScene, Scene, WindowHandle, recording::RenderCommand};
use anyrender_vello_cpu::VelloCpuImageRenderer;
use kurbo::{Affine, Rect, Shape};

#[cfg(feature = "gpu")]
use anyrender::WindowRenderer;
#[cfg(feature = "gpu")]
use std::sync::atomic::{AtomicBool, Ordering};

/// Native presentation uses Vello/wgpu when built with `gpu` and a hardware
/// adapter is available, otherwise a Vello CPU rasterizer and softbuffer.
/// Both paths replay the same scene (including overlays) without rerunning view code.
pub(super) struct Renderer {
    #[cfg(feature = "gpu")]
    window: Option<Arc<dyn WindowHandle>>,
    size: (u32, u32),
    backend: Option<Backend>,
    frame: Scene,
    show_damage: bool,
    #[cfg(feature = "gpu")]
    transparent: bool,
    #[cfg(feature = "gpu")]
    prefer_gpu: bool,
    #[cfg(feature = "gpu")]
    gpu_size: (u32, u32),
}

#[allow(clippy::large_enum_variant)]
enum Backend {
    Cpu(Cpu),
    #[cfg(feature = "gpu")]
    Gpu(Box<anyrender_vello::VelloWindowRenderer>, Arc<AtomicBool>),
}

impl Renderer {
    pub(crate) fn new(transparent: bool) -> Self {
        #[cfg(not(feature = "gpu"))]
        let _ = transparent;
        Self {
            #[cfg(feature = "gpu")]
            window: None,
            size: (0, 0),
            backend: None,
            frame: Scene::new(),
            show_damage: false,
            #[cfg(feature = "gpu")]
            transparent,
            #[cfg(feature = "gpu")]
            prefer_gpu: std::env::var("GLEAM_UI_RENDERER").as_deref() != Ok("cpu"),
            #[cfg(feature = "gpu")]
            gpu_size: (0, 0),
        }
    }

    pub(crate) fn resume(
        &mut self,
        window: Arc<dyn WindowHandle>,
        width: u32,
        height: u32,
        on_ready: impl FnOnce() + 'static,
    ) -> Result<()> {
        self.suspend();
        self.size = (width, height);
        #[cfg(feature = "gpu")]
        if self.prefer_gpu {
            self.window = Some(window.clone());
            // Upstream Vello's native WindowRenderer reports adapter/surface
            // setup failure by panicking. Isolate it from UI state and use a
            // separate CPU surface rather than requesting a software GPU.
            if let Some((gpu, lost)) = gpu_call(|| {
                let options = anyrender_vello::VelloRendererOptions::new()
                    .base_color(if self.transparent {
                        peniko::Color::TRANSPARENT
                    } else {
                        peniko::Color::WHITE
                    })
                    .composite_alpha_mode(if self.transparent {
                        anyrender::CompositeAlphaMode::Transparent
                    } else {
                        anyrender::CompositeAlphaMode::Opaque
                    });
                let mut gpu = Box::new(anyrender_vello::VelloWindowRenderer::with_options(options));
                gpu.resume(window.clone(), width, height, || {});
                if !gpu.complete_resume() {
                    return None;
                }
                let handle = gpu.current_device_handle()?;
                if handle.adapter.get_info().device_type == anyrender_vello::wgpu::DeviceType::Cpu {
                    return None;
                }
                let lost = Arc::new(AtomicBool::new(false));
                let flag = lost.clone();
                handle
                    .device
                    .set_device_lost_callback(move |_, _| flag.store(true, Ordering::Release));
                Some((gpu, lost))
            })
            .flatten()
            {
                self.backend = Some(Backend::Gpu(gpu, lost));
                self.gpu_size = (width, height);
            } else {
                self.prefer_gpu = false;
            }
        }
        if self.backend.is_none() {
            self.backend = Some(Backend::Cpu(Cpu::new(window)?));
        }
        on_ready();
        Ok(())
    }

    pub(crate) fn complete_resume(&mut self) -> bool {
        self.backend.is_some()
    }

    pub(crate) fn is_gpu(&self) -> bool {
        #[cfg(feature = "gpu")]
        return matches!(&self.backend, Some(Backend::Gpu(..)));
        #[cfg(not(feature = "gpu"))]
        false
    }

    pub(crate) fn suspend(&mut self) {
        self.backend = None;
        #[cfg(feature = "gpu")]
        {
            self.window = None;
        }
        self.frame.reset();
    }

    pub(crate) fn set_size(&mut self, width: u32, height: u32) {
        // The presenting backend resizes at its next draw, when errors can be reported.
        self.size = (width, height);
    }

    /// Visualize the CPU raster damage without writing into the retained frame.
    pub(crate) fn show_damage(&mut self, enabled: bool) {
        self.show_damage = enabled;
    }

    pub(crate) fn render(&mut self, draw: impl FnOnce(&mut Scene)) -> Result<()> {
        let (width, height) = self.size;
        if width == 0 || height == 0 {
            return Ok(());
        }
        self.frame.reset();
        draw(&mut self.frame);
        #[cfg(feature = "gpu")]
        if let Some(Backend::Gpu(gpu, lost)) = &mut self.backend {
            let frame = &self.frame;
            if !lost.load(Ordering::Acquire)
                && gpu_call(|| {
                    if self.gpu_size != (width, height) {
                        gpu.set_size(width, height);
                    }
                    gpu.render(|target| frame.replay(target, Affine::IDENTITY));
                })
                .is_some()
                && !lost.load(Ordering::Acquire)
            {
                self.gpu_size = (width, height);
                return Ok(());
            }
            self.prefer_gpu = false;
            self.backend = None;
            if let Some(window) = &self.window {
                self.backend = Some(Backend::Cpu(Cpu::new(window.clone())?));
            }
        }
        let Some(Backend::Cpu(cpu)) = &mut self.backend else {
            return Err(anyhow!("renderer has no active window surface"));
        };
        cpu.present(&mut self.frame, width, height, self.show_damage)
    }
}

#[cfg(feature = "gpu")]
fn gpu_call<T>(f: impl FnOnce() -> T) -> Option<T> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).ok()
}

type Handle = Arc<dyn WindowHandle>;

struct Cpu {
    surface: softbuffer::Surface<Handle, Handle>,
    raster: VelloCpuImageRenderer,
    pixels: Vec<u32>,
    patch: Vec<u8>,
    size: (u32, u32),
    presented: bool,
    last: Scene,
    clip_stack: Vec<Rect>,
    damage_outline: DamageOutline,
}

impl Cpu {
    fn new(window: Handle) -> Result<Self> {
        let context = softbuffer::Context::new(window.clone())
            .map_err(|error| anyhow!("creating CPU display: {error}"))?;
        let surface = softbuffer::Surface::new(&context, window)
            .map_err(|error| anyhow!("creating CPU window surface: {error}"))?;
        let mut raster = VelloCpuImageRenderer::new(1, 1);
        raster.set_glyph_caching(true);
        Ok(Self {
            surface,
            raster,
            pixels: Vec::new(),
            patch: Vec::new(),
            size: (0, 0),
            presented: false,
            last: Scene::new(),
            clip_stack: Vec::new(),
            damage_outline: DamageOutline::default(),
        })
    }

    fn present(
        &mut self,
        frame: &mut Scene,
        width: u32,
        height: u32,
        show_damage: bool,
    ) -> Result<()> {
        ensure!(
            width <= u32::from(u16::MAX)
                && height <= u32::from(u16::MAX)
                && u64::from(width) * u64::from(height) <= 64 * 1024 * 1024,
            "CPU surface exceeds the supported pixel budget"
        );
        let bounds = Rect::new(0.0, 0.0, f64::from(width), f64::from(height));
        let area = if self.size != (width, height) {
            self.surface
                .resize(
                    NonZeroU32::new(width).unwrap(),
                    NonZeroU32::new(height).unwrap(),
                )
                .map_err(|error| anyhow!("resizing CPU surface: {error}"))?;
            self.pixels.resize(width as usize * height as usize, 0);
            self.size = (width, height);
            self.presented = false;
            self.damage_outline = DamageOutline::default();
            Some(bounds)
        } else {
            damage(&self.last, frame, bounds, &mut self.clip_stack)
        };
        let patch = area.map(|area| {
            Rect::new(
                area.x0.floor(),
                area.y0.floor(),
                area.x1.ceil(),
                area.y1.ceil(),
            )
        });
        if let Some(area) = patch.and_then(pixel_rect) {
            let (w, h) = (area.width.get(), area.height.get());
            self.raster.resize(w, h);
            let origin = Affine::translate((-f64::from(area.x), -f64::from(area.y)));
            self.raster
                .render_to_vec(|target| frame.replay(target, origin), &mut self.patch);
            let start = area.y as usize * width as usize + area.x as usize;
            for (y, row) in self.patch.chunks_exact(w as usize * 4).enumerate() {
                let start = start + y * width as usize;
                for (pixel, rgba) in self.pixels[start..start + w as usize]
                    .iter_mut()
                    .zip(row.chunks_exact(4))
                {
                    // Softbuffer has no alpha. Composite premultiplied Vello RGBA over white.
                    let white = 255 - u32::from(rgba[3]);
                    let channel = |n: usize| (u32::from(rgba[n]) + white).min(255);
                    *pixel = channel(0) << 16 | channel(1) << 8 | channel(2);
                }
            }
        }
        std::mem::swap(&mut self.last, frame);
        let previous_presented = std::mem::take(&mut self.presented);
        let mut buffer = self
            .surface
            .buffer_mut()
            .map_err(|error| anyhow!("acquiring CPU surface buffer: {error}"))?;
        // A buffer one frame old already contains every undamaged pixel. With
        // double buffering or on exposure use the retained full framebuffer.
        let reuse = previous_presented && buffer.age() == 1;
        let upload = self.damage_outline.composite(
            &self.pixels,
            &mut buffer,
            width as usize,
            patch,
            show_damage,
            reuse,
        );
        let result = match upload.and_then(pixel_rect) {
            Some(area) => buffer.present_with_damage(&[area]),
            None => buffer.present(),
        };
        result.map_err(|error| anyhow!("presenting CPU surface: {error}"))?;
        self.presented = true;
        Ok(())
    }
}

#[derive(Default)]
struct DamageOutline {
    last_patch: Option<Rect>,
    visible: Option<Rect>,
}

impl DamageOutline {
    fn composite(
        &mut self,
        clean: &[u32],
        buffer: &mut [u32],
        stride: usize,
        patch: Option<Rect>,
        show: bool,
        reuse: bool,
    ) -> Option<Rect> {
        self.last_patch = patch.or(self.last_patch);
        let next = self.last_patch.filter(|_| show);
        let moved = self.visible != next;
        let mut upload = patch;
        if reuse {
            if let Some(update) = patch {
                copy_rect(clean, buffer, stride, update);
            }
            if let Some(previous) = self.visible.filter(|_| moved) {
                copy_rect(clean, buffer, stride, previous);
                upload = Some(upload.map_or(previous, |r| r.union(previous)));
            }
        } else {
            buffer.copy_from_slice(clean);
        }
        if let Some(rect) = next.filter(|_| moved || !reuse || patch.is_some()) {
            stroke_pixels(buffer, stride, rect);
            upload = Some(upload.map_or(rect, |r| r.union(rect)));
        }
        self.visible = next;
        if reuse { upload } else { None }
    }
}

fn copy_rect(source: &[u32], target: &mut [u32], stride: usize, rect: Rect) {
    for y in rect.y0 as usize..rect.y1 as usize {
        let row = y * stride + rect.x0 as usize..y * stride + rect.x1 as usize;
        target[row.clone()].copy_from_slice(&source[row]);
    }
}

fn stroke_pixels(buffer: &mut [u32], stride: usize, rect: Rect) {
    let (x0, y0, x1, y1) = (
        rect.x0 as usize,
        rect.y0 as usize,
        rect.x1 as usize,
        rect.y1 as usize,
    );
    let border = 0x00de4d2a;
    for y in y0..y1 {
        let row = &mut buffer[y * stride + x0..y * stride + x1];
        if y - y0 < 2 || y1 - y <= 2 || row.len() <= 4 {
            row.fill(border);
        } else {
            let end = row.len();
            row[..2].fill(border);
            row[end - 2..].fill(border);
        }
    }
}

fn pixel_rect(rect: Rect) -> Option<softbuffer::Rect> {
    Some(softbuffer::Rect {
        x: rect.x0 as u32,
        y: rect.y0 as u32,
        width: NonZeroU32::new(rect.width() as u32)?,
        height: NonZeroU32::new(rect.height() as u32)?,
    })
}

fn damage(previous: &Scene, current: &Scene, bounds: Rect, clips: &mut Vec<Rect>) -> Option<Rect> {
    let old = &previous.commands;
    let new = &current.commands;
    let common = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    if common == old.len() && common == new.len() {
        return None;
    }
    let tail = old[common..]
        .iter()
        .rev()
        .zip(new[common..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let old = affected(old, common..old.len() - tail, bounds, clips);
    let new = affected(new, common..new.len() - tail, bounds, clips);
    old.map_or(new, |a| Some(new.map_or(a, |b| a.union(b))))
}

fn affected(
    commands: &[RenderCommand],
    changed: Range<usize>,
    bounds: Rect,
    clips: &mut Vec<Rect>,
) -> Option<Rect> {
    if changed.is_empty() {
        return None;
    }
    // These operations can sample unrelated pixels outside the primitive bounds.
    if commands.iter().any(|cmd| match cmd {
        RenderCommand::PushLayer(layer) => {
            layer.filter.is_some() || layer.backdrop_filter.is_some()
        }
        RenderCommand::PushMaskLayer(_) => true,
        _ => false,
    }) {
        return Some(bounds);
    }
    clips.clear();
    clips.push(bounds);
    let mut result: Option<Rect> = None;
    for (index, cmd) in commands.iter().take(changed.end).enumerate() {
        let clip = *clips.last().unwrap_or(&bounds);
        let active = changed.contains(&index);
        let extent = match cmd {
            RenderCommand::PushClipLayer(cmd) => {
                let rect = cmd
                    .transform
                    .transform_rect_bbox(cmd.clip.bounding_box())
                    .inflate(1.0, 1.0);
                clips.push(clip.intersect(rect));
                rect
            }
            RenderCommand::PushLayer(cmd) => {
                let rect = cmd
                    .transform
                    .transform_rect_bbox(cmd.clip.bounding_box())
                    .inflate(1.0, 1.0);
                clips.push(clip.intersect(rect));
                rect
            }
            RenderCommand::PopLayer => {
                clips.pop();
                clip
            }
            _ if !active => continue,
            RenderCommand::Fill(cmd) => cmd
                .transform
                .transform_rect_bbox(cmd.shape.bounding_box())
                .inflate(1.0, 1.0),
            RenderCommand::Stroke(cmd) => {
                let outset = cmd.style.width * cmd.style.miter_limit.max(2.0) / 2.0;
                cmd.transform
                    .transform_rect_bbox(cmd.shape.bounding_box().inflate(outset, outset))
                    .inflate(1.0, 1.0)
            }
            // Glyph bounds, including synthetic emboldening, can be wider than
            // their advances. UI glyph runs are already clipped to their node.
            RenderCommand::GlyphRun(_) => clip,
            RenderCommand::BoxShadow(cmd) => {
                let spread = cmd.spread.abs() + cmd.std_dev * 4.0;
                cmd.transform
                    .transform_rect_bbox(
                        cmd.box_shape.bounding_box().inflate(spread, spread) + cmd.offset,
                    )
                    .inflate(1.0, 1.0)
            }
            RenderCommand::PushMaskLayer(_) => unreachable!(),
        };
        if active {
            let local = extent.intersect(clip);
            if local.width() > 0.0 && local.height() > 0.0 {
                result = Some(result.map_or(local, |acc| acc.union(local)));
            }
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use anyrender::AntiAliasing;
    use peniko::{Color, Fill};

    use super::*;

    #[test]
    fn repaint_covers_both_old_and_new_clipped_pixels() {
        let viewport = Rect::new(0.0, 0.0, 400.0, 300.0);
        let draw = |x| {
            let mut scene = Scene::new();
            scene.push_clip_layer(
                Fill::NonZero,
                Affine::IDENTITY,
                &Rect::new(20.0, 20.0, 150.0, 150.0),
            );
            scene.fill(
                Fill::NonZero,
                Affine::IDENTITY,
                Color::BLACK,
                None,
                &Rect::new(x, 30.0, x + 30.0, 50.0),
                AntiAliasing::Enabled,
            );
            scene.pop_layer();
            scene
        };
        let old = draw(10.0);
        let new = draw(50.0);
        let mut clips = Vec::new();
        assert_eq!(
            damage(&old, &new, viewport, &mut clips),
            Some(Rect::new(19.0, 29.0, 81.0, 51.0))
        );
        assert_eq!(damage(&new, &new, viewport, &mut clips), None);
    }

    #[test]
    fn damage_outline_restores_pixels_when_moving_or_disabled() {
        let first = Rect::new(0.0, 0.0, 3.0, 3.0);
        let second = Rect::new(4.0, 4.0, 8.0, 8.0);
        let clean = [0x00123723_u32; 64];
        let mut buffer = clean;
        let mut outline = DamageOutline::default();
        outline.composite(&clean, &mut buffer, 8, Some(first), true, true);
        assert_ne!(buffer[0], clean[0]);
        outline.composite(&clean, &mut buffer, 8, Some(second), true, true);
        assert_eq!(buffer[0], clean[0]);
        assert_ne!(buffer[63], clean[63]);
        outline.composite(&clean, &mut buffer, 8, None, false, true);
        assert_eq!(buffer, clean);
    }

    #[test]
    fn cropped_raster_matches_pixels_of_a_full_frame() {
        let clip = Rect::new(12.0, 9.0, 76.0, 51.0).to_rounded_rect(7.0);
        let mut scene = Scene::new();
        scene.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &clip);
        scene.fill(
            Fill::NonZero,
            Affine::IDENTITY,
            Color::from_rgba8(15, 111, 91, 175),
            None,
            &Rect::new(8.3, 10.2, 72.8, 46.9),
            AntiAliasing::Enabled,
        );
        scene.pop_layer();

        let mut raster = VelloCpuImageRenderer::new(80, 64);
        let mut whole = Vec::new();
        raster.render_to_vec(|target| scene.replay(target, Affine::IDENTITY), &mut whole);
        raster.resize(36, 28);
        let mut patch = Vec::new();
        raster.render_to_vec(
            |target| scene.replay(target, Affine::translate((-11.0, -7.0))),
            &mut patch,
        );
        for (y, actual) in patch.chunks_exact(36 * 4).enumerate() {
            let start = ((y + 7) * 80 + 11) * 4;
            assert_eq!(actual, &whole[start..start + actual.len()]);
        }
    }
}
