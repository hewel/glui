use std::{num::NonZeroU32, ops::Range, sync::Arc};

use anyhow::{Result, anyhow, ensure};
use anyrender::{ImageRenderer, PaintScene, Scene, WindowHandle, recording::RenderCommand};
use anyrender_vello_cpu::VelloCpuImageRenderer;
use kurbo::{Affine, Rect, Shape};

use super::{FrameProfile, Stage};

#[cfg(feature = "gpu")]
mod gpu;
#[cfg(feature = "gpu")]
mod gui;

pub(super) fn cpu_glyph_cache_enabled() -> bool {
    cpu_glyph_cache_enabled_from(std::env::var("GLUI_CPU_GLYPH_CACHE").ok().as_deref())
}

fn cpu_glyph_cache_enabled_from(value: Option<&str>) -> bool {
    !value.is_some_and(|value| {
        let value = value.trim();
        value == "0" || value.eq_ignore_ascii_case("false") || value.eq_ignore_ascii_case("off")
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PresentStatus {
    Presented,
    #[cfg(feature = "gpu")]
    SkippedRetry,
    #[cfg(feature = "gpu")]
    DeviceLost,
}

#[cfg(feature = "gpu")]
impl PresentStatus {
    pub(super) fn or_cpu(
        self,
        profile: &FrameProfile,
        fallback: impl FnOnce() -> Result<()>,
    ) -> Result<Self> {
        match self {
            Self::DeviceLost => {
                profile.device_lost();
                fallback()?;
                profile.cpu_fallback();
                Ok(Self::Presented)
            }
            Self::Presented | Self::SkippedRetry => Ok(self),
        }
    }
}

/// Native presentation defaults to `wgpu-gui`, then tries the Vello GPU
/// reference backend (`GLUI_RENDERER=vello`). CPU rendering (`GLUI_RENDERER=cpu`)
/// is the fallback and the only backend in builds without `gpu`.
pub(super) struct Renderer {
    #[cfg(feature = "gpu")]
    window: Option<Arc<dyn WindowHandle>>,
    size: (u32, u32),
    backend: Option<Backend>,
    frame: Scene,
    #[cfg(feature = "gpu")]
    transparent: bool,
    #[cfg(feature = "gpu")]
    gpu_order: &'static [Preference],
}

#[cfg(feature = "gpu")]
#[derive(Clone, Copy, Debug, PartialEq)]
enum Preference {
    Cpu,
    Vello,
    Gui,
}

#[cfg(feature = "gpu")]
fn preference_from(value: Option<&str>) -> Preference {
    match value {
        Some("cpu") => Preference::Cpu,
        Some("vello" | "vello-gpu") => Preference::Vello,
        _ => Preference::Gui,
    }
}

#[cfg(feature = "gpu")]
fn gpu_order(value: Option<&str>) -> &'static [Preference] {
    use Preference::*;
    match preference_from(value) {
        Cpu => &[],
        Vello => &[Vello],
        Gui if value == Some("wgpu-gui") => &[Gui],
        Gui => &[Gui, Vello],
    }
}

#[cfg(feature = "gpu")]
enum Hardware {
    Vello(Box<gpu::Gpu>),
    Gui(Box<gui::Gui>),
}

#[allow(clippy::large_enum_variant)]
enum Backend {
    Cpu(Cpu),
    #[cfg(feature = "gpu")]
    Gpu(Hardware),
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
            #[cfg(feature = "gpu")]
            transparent,
            #[cfg(feature = "gpu")]
            gpu_order: gpu_order(std::env::var("GLUI_RENDERER").ok().as_deref()),
        }
    }

    pub(crate) fn resume(
        &mut self,
        window: Arc<dyn WindowHandle>,
        width: u32,
        height: u32,
        profile: &FrameProfile,
        prepare: impl FnOnce(),
    ) -> Result<()> {
        #[cfg(not(feature = "gpu"))]
        let _ = profile;
        self.suspend();
        self.size = (width, height);
        #[cfg(feature = "gpu")]
        if !self.gpu_order.is_empty() {
            let probe = || {
                self.gpu_order.iter().find_map(|preference| {
                    crate::diagnostics::probe_gpu(|| match preference {
                        Preference::Gui => {
                            gui::Gui::new(window.clone(), width, height, self.transparent)
                                .map(Hardware::Gui)
                        }
                        Preference::Vello => {
                            gpu::Gpu::new(window.clone(), width, height, self.transparent)
                                .map(Hardware::Vello)
                        }
                        Preference::Cpu => unreachable!(),
                    })
                })
            };
            // Linux exposes the surface handles directly. Other platforms can
            // marshal handle access back to the event loop, so never join a
            // worker there. Gleam, input and layout stay on the UI thread.
            #[cfg(target_os = "linux")]
            let backend = std::thread::scope(|scope| {
                let worker = scope.spawn(probe);
                prepare();
                worker
                    .join()
                    .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
            });
            #[cfg(not(target_os = "linux"))]
            let backend = {
                let backend = probe();
                prepare();
                backend
            };
            if let Some(gpu) = backend {
                self.window = Some(window);
                self.activate(Backend::Gpu(gpu));
                return Ok(());
            }
            eprintln!("Glui: hardware GPU unavailable, using CPU rendering");
            profile.cpu_fallback();
            self.gpu_order = &[];
        } else {
            prepare();
        }
        #[cfg(not(feature = "gpu"))]
        prepare();
        self.activate(Backend::Cpu(Cpu::new(window)?));
        Ok(())
    }

    fn activate(&mut self, backend: Backend) {
        self.backend = Some(backend);
        if std::env::var("GLUI_GPU_ALLOC_REPORT").as_deref() == Ok("1") {
            eprintln!(
                "{}",
                serde_json::json!({"type": "renderer", "backend": self.backend_name()})
            );
        }
    }

    pub(super) fn backend_name(&self) -> &'static str {
        match &self.backend {
            #[cfg(feature = "gpu")]
            Some(Backend::Gpu(Hardware::Gui(_))) => "wgpu-gui",
            #[cfg(feature = "gpu")]
            Some(Backend::Gpu(Hardware::Vello(_))) => "vello-gpu",
            _ => "cpu",
        }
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

    pub(super) fn render(
        &mut self,
        app: &mut super::App,
        scale: f64,
        active: bool,
        notify: impl Fn(),
    ) -> Result<PresentStatus> {
        #[cfg(feature = "gpu")]
        if let Some(Backend::Gpu(gpu)) = &mut self.backend {
            let (width, height) = self.size;
            let profile = app.painter.profile().clone();
            let status = gpu_call(|| match gpu {
                Hardware::Gui(gui) => gui.render(
                    self.size,
                    &profile,
                    |list| {
                        app.painter.paint_list(
                            &app.scene,
                            list,
                            self.size,
                            scale,
                            app.hovered,
                            app.focused.filter(|_| active),
                            app.pressed,
                        );
                    },
                    &notify,
                ),
                Hardware::Vello(gpu) => gpu.render(
                    width,
                    height,
                    &profile,
                    |target| paint(app, target, self.size, scale, active),
                    &notify,
                ),
            })
            .unwrap_or(PresentStatus::DeviceLost);
            return status.or_cpu(&profile, || {
                // Only repeat painting, never input processing or Gleam updates.
                eprintln!("Glui: GPU rendering failed, switching to CPU rendering");
                self.gpu_order = &[];
                self.backend = None;
                if let Some(window) = self.window.take() {
                    self.activate(Backend::Cpu(Cpu::new(window)?));
                }
                self.render_cpu(app, scale, active, notify)
            });
        }
        self.render_cpu(app, scale, active, notify)?;
        Ok(PresentStatus::Presented)
    }

    fn render_cpu(
        &mut self,
        app: &mut super::App,
        scale: f64,
        active: bool,
        notify: impl FnOnce(),
    ) -> Result<()> {
        let (width, height) = self.size;
        let Some(Backend::Cpu(cpu)) = &mut self.backend else {
            return Err(anyhow!("renderer has no active window surface"));
        };
        {
            let _encode = app.painter.profile().enter(Stage::SceneEncode);
            self.frame.reset();
            paint(app, &mut self.frame, self.size, scale, active);
        }
        let _present = app.painter.profile().enter(Stage::CpuPresent);
        notify();
        cpu.present(&mut self.frame, width, height, app.show_damage())
    }
}

fn paint(
    app: &mut super::App,
    target: &mut impl PaintScene,
    size: (u32, u32),
    scale: f64,
    active: bool,
) {
    app.painter.paint(
        &app.scene,
        target,
        size,
        scale,
        app.hovered,
        app.focused.filter(|_| active),
        app.pressed,
    );
    app.overlay(target, scale);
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
    last: Scene,
    clip_stack: Vec<Rect>,
    last_patch: Option<Rect>,
    history: BufferHistory,
}

impl Cpu {
    fn new(window: Handle) -> Result<Self> {
        let context = softbuffer::Context::new(window.clone())
            .map_err(|error| anyhow!("creating CPU display: {error}"))?;
        let surface = softbuffer::Surface::new(&context, window)
            .map_err(|error| anyhow!("creating CPU window surface: {error}"))?;
        let mut raster = VelloCpuImageRenderer::new(1, 1);
        raster.set_glyph_caching(cpu_glyph_cache_enabled());
        Ok(Self {
            surface,
            raster,
            pixels: Vec::new(),
            patch: Vec::new(),
            size: (0, 0),
            last: Scene::new(),
            clip_stack: Vec::new(),
            last_patch: None,
            history: BufferHistory::default(),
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
            self.history.clear();
            self.last_patch = None;
            self.size = (0, 0);
            self.surface
                .resize(
                    NonZeroU32::new(width).unwrap(),
                    NonZeroU32::new(height).unwrap(),
                )
                .map_err(|error| anyhow!("resizing CPU surface: {error}"))?;
            self.pixels.resize(width as usize * height as usize, 0);
            self.size = (width, height);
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
        self.last_patch = patch.or(self.last_patch);
        let current = FrameDamage {
            patch,
            outline: self.last_patch.filter(|_| show_damage),
        };
        let mut buffer = self.surface.buffer_mut().map_err(|error| {
            self.history.clear();
            anyhow!("acquiring CPU surface buffer: {error}")
        })?;
        let age = buffer.age();
        let upload =
            self.history
                .composite(&self.pixels, &mut buffer, width as usize, current, age);
        let result = if let Some(upload) = upload {
            let mut damage = [pixel_rect(bounds).unwrap(); MAX_DAMAGE_RECTS];
            let mut count = 0;
            for rect in upload.iter().filter_map(pixel_rect) {
                damage[count] = rect;
                count += 1;
            }
            let damage = &damage[..count];
            // X11 supports u16 dimensions but only i16 damage destinations.
            if damage
                .iter()
                .any(|rect| rect.x > i16::MAX as u32 || rect.y > i16::MAX as u32)
            {
                buffer.present()
            } else {
                buffer.present_with_damage(damage)
            }
        } else {
            buffer.present()
        };
        if let Err(error) = result {
            self.history.clear();
            return Err(anyhow!("presenting CPU surface: {error}"));
        }
        self.history.record(current);
        Ok(())
    }
}

const MAX_BUFFER_AGE: usize = 3;
// The clean patches plus the stale, last visible and next outline.
const MAX_DAMAGE_RECTS: usize = MAX_BUFFER_AGE + 3;

#[derive(Clone, Copy, Default)]
struct FrameDamage {
    patch: Option<Rect>,
    outline: Option<Rect>,
}

#[derive(Default)]
struct BufferHistory {
    frames: [FrameDamage; MAX_BUFFER_AGE],
    len: usize,
}

impl BufferHistory {
    fn clear(&mut self) {
        self.len = 0;
    }

    fn record(&mut self, frame: FrameDamage) {
        self.frames.rotate_right(1);
        self.frames[0] = frame;
        self.len = (self.len + 1).min(MAX_BUFFER_AGE);
    }

    fn composite(
        &self,
        clean: &[u32],
        buffer: &mut [u32],
        stride: usize,
        current: FrameDamage,
        age: u8,
    ) -> Option<DamageRects> {
        let age = usize::from(age);
        if age == 0 || age > self.len {
            buffer.copy_from_slice(clean);
            if let Some(outline) = current.outline {
                stroke_pixels(buffer, stride, outline);
            }
            return None;
        }

        // The buffer contains frame `age - 1`. Copy clean pixels changed *since*
        // then, not that frame's patch, and restore the outline on that buffer.
        // Include these writes in the damage passed to backends that flush the buffer.
        let mut upload = DamageRects::default();
        upload.add(current.patch);
        for frame in &self.frames[..age - 1] {
            upload.add(frame.patch);
        }
        for rect in upload.iter() {
            copy_rect(clean, buffer, stride, rect);
        }
        let stale = self.frames[age - 1].outline;
        let latest = self.frames[0].outline;
        if let Some(outline) = stale.filter(|_| stale != current.outline) {
            for band in outline_bands(outline) {
                if !upload.iter().any(|rect| rect.contains_rect(band)) {
                    copy_rect(clean, buffer, stride, band);
                }
            }
            upload.add(Some(outline));
        }

        if let Some(outline) = current.outline {
            let redraw =
                stale != current.outline || upload.iter().any(|rect| rect.overlaps(outline));
            if redraw {
                stroke_pixels(buffer, stride, outline);
            }
            if redraw || latest != current.outline {
                upload.add(Some(outline));
            }
        }
        if latest != current.outline {
            upload.add(latest);
        }

        // Repairs to an older back buffer don't imply a visible change. A redraw
        // without a visible change may be an exposure, so still present in full.
        if current.patch.is_none() && latest == current.outline {
            None
        } else {
            Some(upload)
        }
    }
}

#[derive(Default)]
struct DamageRects {
    rects: [Option<Rect>; MAX_DAMAGE_RECTS],
}

impl DamageRects {
    fn add(&mut self, rect: Option<Rect>) {
        let Some(rect) = rect else { return };
        for entry in &mut self.rects {
            if let Some(other) = *entry {
                if other.contains_rect(rect) {
                    return;
                }
                if rect.contains_rect(other) {
                    *entry = None;
                }
            }
        }
        *self.rects.iter_mut().find(|entry| entry.is_none()).unwrap() = Some(rect);
    }

    fn iter(&self) -> impl Iterator<Item = Rect> + '_ {
        self.rects.iter().flatten().copied()
    }
}

fn copy_rect(source: &[u32], target: &mut [u32], stride: usize, rect: Rect) {
    let (x0, x1) = (rect.x0 as usize, rect.x1 as usize);
    let (y0, y1) = (rect.y0 as usize, rect.y1 as usize);
    if x0 == 0 && x1 == stride {
        let rows = y0 * stride..y1 * stride;
        target[rows.clone()].copy_from_slice(&source[rows]);
    } else {
        for y in y0..y1 {
            let row = y * stride + x0..y * stride + x1;
            target[row.clone()].copy_from_slice(&source[row]);
        }
    }
}

fn outline_bands(rect: Rect) -> impl Iterator<Item = Rect> {
    let Rect { x0, y0, x1, y1 } = rect;
    let top = (y0 + 2.0).min(y1);
    let bottom = (y1 - 2.0).max(top);
    let left = (x0 + 2.0).min(x1);
    let right = (x1 - 2.0).max(left);
    [
        Rect::new(x0, y0, x1, top),
        Rect::new(x0, top, left, bottom),
        Rect::new(right, top, x1, bottom),
        Rect::new(x0, bottom, x1, y1),
    ]
    .into_iter()
    .filter(|band| band.width() > 0.0 && band.height() > 0.0)
}

fn stroke_pixels(buffer: &mut [u32], stride: usize, rect: Rect) {
    for band in outline_bands(rect) {
        let (x0, x1) = (band.x0 as usize, band.x1 as usize);
        for y in band.y0 as usize..band.y1 as usize {
            buffer[y * stride + x0..y * stride + x1].fill(0x00de4d2a);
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
    if old == Some(bounds) {
        return old;
    }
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
                let rect = cmd.box_shape.bounding_box();
                let ink = if matches!(cmd.kind, anyrender::BoxShadowKind::Inset) {
                    rect
                } else {
                    let spread = cmd.spread.abs() + cmd.std_dev * 4.0;
                    rect.inflate(spread, spread) + cmd.offset
                };
                cmd.transform.transform_rect_bbox(ink).inflate(1.0, 1.0)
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

    #[cfg(feature = "gpu")]
    #[test]
    fn renderer_preference_and_startup_fallbacks() {
        use Preference::*;
        for (value, preferred, order) in [
            (None, Gui, &[Gui, Vello][..]),
            (Some("unknown"), Gui, &[Gui, Vello]),
            (Some("wgpu-gui"), Gui, &[Gui]),
            (Some("vello"), Vello, &[Vello]),
            (Some("vello-gpu"), Vello, &[Vello]),
            (Some("cpu"), Cpu, &[]),
        ] {
            assert_eq!(preference_from(value), preferred, "{value:?}");
            assert_eq!(gpu_order(value), order, "{value:?}");
        }
    }

    #[test]
    fn cpu_glyph_cache_is_opt_out() {
        assert!(cpu_glyph_cache_enabled_from(None));
        for value in ["1", "true", "on", " ON ", "", "unknown"] {
            assert!(cpu_glyph_cache_enabled_from(Some(value)));
        }
        for value in ["0", "false", "off", " 0 ", "\tFaLsE\n", " OFF "] {
            assert!(!cpu_glyph_cache_enabled_from(Some(value)));
        }
    }

    #[cfg(feature = "gpu")]
    #[test]
    fn only_device_loss_repaints_and_cpu_errors_are_not_presentations() -> Result<()> {
        use PresentStatus::*;
        let profile = FrameProfile::enabled();
        for status in [SkippedRetry, Presented] {
            assert_eq!(
                status.or_cpu(&profile, || panic!("unexpected fallback"))?,
                status
            );
        }
        let mut paints = 0;
        let status = DeviceLost.or_cpu(&profile, || {
            paints += 1;
            Ok(())
        })?;
        assert_eq!((paints, status), (1, Presented));
        assert!(
            DeviceLost
                .or_cpu(&profile, || Err(anyhow!("CPU failed")))
                .is_err()
        );
        assert_eq!(profile.take_faults(), (2, 1));
        Ok(())
    }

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
    fn double_and_triple_buffer_swaps_repair_only_changed_regions() {
        for buffer_count in [2, 3] {
            let mut history = BufferHistory::default();
            let mut clean = [0x00123723; 64];
            let mut buffers = [[0; 64]; 3];
            let mut last_use = [None; 3];
            // The exposure frame still swaps, so it counts toward the next buffer's age.
            let changes = [Some((0, 0)), Some((7, 7)), Some((2, 2)), None, Some((5, 5))];
            for (index, change) in changes.into_iter().enumerate() {
                let slot = index % buffer_count;
                let age = last_use[slot].map_or(0, |last| (index - last) as u8);
                let patch = change.map(|(x, y)| {
                    clean[y * 8 + x] = index as u32 + 1;
                    Rect::new(x as f64, y as f64, (x + 1) as f64, (y + 1) as f64)
                });
                let current = FrameDamage {
                    patch,
                    outline: None,
                };
                let upload = history.composite(&clean, &mut buffers[slot], 8, current, age);
                assert_eq!(buffers[slot], clean, "buffer age {age}, frame {index}");
                if age > 0 && patch.is_some() {
                    let upload = upload.expect("aged buffers with visible damage update partially");
                    assert!(
                        !upload
                            .iter()
                            .any(|r| r.contains_rect(Rect::new(4.0, 4.0, 5.0, 5.0))),
                        "disjoint edits must not turn into a full-window upload"
                    );
                } else {
                    assert!(
                        upload.is_none(),
                        "new buffers and exposures present in full"
                    );
                }
                history.record(current);
                last_use[slot] = Some(index);
            }
        }
    }

    #[test]
    fn damage_outline_moves_and_hides_across_buffer_swaps() {
        let first = Rect::new(0.0, 0.0, 7.0, 6.0);
        let second = Rect::new(5.0, 3.0, 12.0, 8.0);
        let mut clean = [0x00123723; 96];
        let mut history = BufferHistory::default();
        let mut buffers = [[0; 96]; 3];
        let steps = [
            (Some(first), Some(first)),
            (Some(second), Some(second)),
            (None, Some(second)),
            (None, Some(second)),
            (Some(first), Some(first)),
            (None, None),
            (None, None),
            (None, Some(first)),
            (None, Some(first)),
        ];
        for (index, (patch, outline)) in steps.into_iter().enumerate() {
            if let Some(patch) = patch {
                for (i, pixel) in clean.iter_mut().enumerate() {
                    let (x, y) = ((i % 12) as f64, (i / 12) as f64);
                    if x >= patch.x0 && x < patch.x1 && y >= patch.y0 && y < patch.y1 {
                        *pixel = index as u32 + 1;
                    }
                }
            }
            let current = FrameDamage { patch, outline };
            let age = if index < buffers.len() { 0 } else { 3 };
            let slot = index % buffers.len();
            let upload = history.composite(&clean, &mut buffers[slot], 12, current, age);
            let expected: [u32; 96] = std::array::from_fn(|i| {
                let (x, y) = ((i % 12) as f64, (i / 12) as f64);
                if outline.is_some_and(|r| {
                    x >= r.x0
                        && x < r.x1
                        && y >= r.y0
                        && y < r.y1
                        && (x < r.x0 + 2.0 || x >= r.x1 - 2.0 || y < r.y0 + 2.0 || y >= r.y1 - 2.0)
                }) {
                    0x00de4d2a
                } else {
                    clean[i]
                }
            });
            assert_eq!(buffers[slot], expected, "overlay mismatch on frame {index}");
            if index == 7 {
                // This back buffer already had the right outline. The window did not.
                let upload = upload.expect("restoring a visible outline still submits damage");
                assert!(upload.iter().any(|rect| rect.contains_rect(first)));
            }
            history.record(current);
        }
    }

    #[test]
    fn untrusted_buffer_age_restores_the_entire_current_frame() {
        let mut history = BufferHistory::default();
        let patch = Some(Rect::new(0.0, 0.0, 3.0, 3.0));
        let clean = [0x00123723; 16];
        let mut buffer = clean;
        let initial = FrameDamage {
            patch,
            outline: None,
        };
        for _ in 0..MAX_BUFFER_AGE {
            history.record(initial);
        }

        // A failed present can leave a painted outline in storage that still reports age one.
        let failed = FrameDamage {
            patch,
            outline: patch,
        };
        assert!(
            history
                .composite(&clean, &mut buffer, 4, failed, 1)
                .is_some()
        );
        assert_ne!(buffer, clean);
        history.clear();
        let unchanged = FrameDamage::default();
        assert!(
            history
                .composite(&clean, &mut buffer, 4, unchanged, 1)
                .is_none()
        );
        assert_eq!(buffer, clean);

        // An age outside the retained history cannot use an incomplete damage chain.
        for _ in 0..MAX_BUFFER_AGE {
            history.record(unchanged);
        }
        let mut older_buffer = [0; 16];
        assert!(
            history
                .composite(&clean, &mut older_buffer, 4, unchanged, 4)
                .is_none()
        );
        assert_eq!(older_buffer, clean);

        // After resizing, a nonzero age must not refer to the old dimensions.
        history.clear();
        let resized = [0x00213734; 6];
        let mut reused = [0; 6];
        let resized_frame = FrameDamage {
            patch: Some(Rect::new(0.0, 0.0, 2.0, 3.0)),
            outline: None,
        };
        assert!(
            history
                .composite(&resized, &mut reused, 2, resized_frame, 2)
                .is_none()
        );
        assert_eq!(reused, resized);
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
