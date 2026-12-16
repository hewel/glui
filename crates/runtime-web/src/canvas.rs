use anyhow::{Result, ensure};
use anyrender::ImageRenderer;
use anyrender_vello_cpu::VelloCpuImageRenderer;
use glui_runtime_core::{PreparedFrame, Viewport};

const PIXELS: u32 = 4_000_000;
// Vello takes u16 dimensions; leave room for tile padding and browser limits.
const MAX_SIDE: f64 = 32_767.;

pub(crate) fn viewport(width: f64, height: f64, dpr: f64) -> Result<Viewport> {
    ensure!(
        width.is_finite() && height.is_finite() && width >= 0. && height >= 0.,
        "invalid CSS size"
    );
    ensure!(dpr.is_finite() && dpr > 0., "invalid device pixel ratio");
    if width == 0. || height == 0. {
        return Ok(Viewport {
            size: (0, 0),
            scale: dpr,
        });
    }
    // Cancel DPR algebraically before squaring so a large DPR cannot overflow.
    let scale = dpr
        .min((f64::from(PIXELS) / width / height).sqrt())
        .min(MAX_SIDE / width.max(height));
    ensure!(scale > 0., "CSS size out of range");
    let side = |css: f64| (css * scale).round().max(1.) as u32;
    let (mut w, mut h) = (side(width), side(height));
    // Rounding both sides up can overshoot even with the capped scale.
    if w * h > PIXELS {
        w = (width * scale).floor() as u32;
        h = (height * scale).floor() as u32;
    }
    Ok(Viewport {
        size: (w, h),
        scale,
    })
}

pub(crate) struct CpuCanvas {
    renderer: VelloCpuImageRenderer,
    size: (u32, u32),
    pixels: Vec<u8>,
}

impl Default for CpuCanvas {
    fn default() -> Self {
        Self {
            renderer: VelloCpuImageRenderer::new(1, 1),
            size: (1, 1),
            pixels: Vec::new(),
        }
    }
}

impl CpuCanvas {
    pub fn render(&mut self, frame: PreparedFrame<'_>) -> &[u8] {
        if self.size == frame.size {
            self.renderer.reset();
        } else {
            self.size = frame.size;
            self.renderer.resize(self.size.0, self.size.1);
        }
        self.renderer
            .render_to_vec(|scene| frame.paint_into(scene), &mut self.pixels);
        over_white(&mut self.pixels);
        &self.pixels
    }
}

fn over_white(pixels: &mut [u8]) {
    for rgba in pixels.chunks_exact_mut(4) {
        let white = 255 - rgba[3];
        for channel in &mut rgba[..3] {
            *channel = channel.saturating_add(white);
        }
        rgba[3] = 255;
    }
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn present(
    context: &web_sys::CanvasRenderingContext2d,
    (w, h): (u32, u32),
    pixels: &[u8],
) -> Result<(), wasm_bindgen::JsValue> {
    // A previous view may be detached after WASM memory growth.
    let image =
        web_sys::ImageData::new_with_u8_clamped_array_and_sh(wasm_bindgen::Clamped(pixels), w, h)?;
    context.put_image_data(&image, 0., 0.)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn premultiplied_rgba_becomes_opaque() {
        let mut pixels = [0, 0, 0, 0, 128, 64, 0, 128, 15, 30, 45, 255];
        over_white(&mut pixels);
        assert_eq!(
            pixels,
            [255, 255, 255, 255, 255, 191, 127, 255, 15, 30, 45, 255]
        );
    }

    #[test]
    fn dpr_and_area_cap_preserve_logical_extent() -> Result<()> {
        let small = viewport(320., 200., 1.5)?;
        assert_eq!((small.size, small.scale), ((480, 300), 1.5));
        for (width, height) in [
            (3840., 2160.),
            (2001., 2000.),
            (2000., 2001.),
            (100_000., 10.),
        ] {
            let Viewport {
                size: (w, h),
                scale,
            } = viewport(width, height, 3.)?;
            assert!(w * h <= PIXELS && w.max(h) <= MAX_SIDE as u32);
            assert!((width * scale - f64::from(w)).abs() <= 1.);
            assert!((height * scale - f64::from(h)).abs() <= 1.);
        }
        assert!(viewport(1., 1., 0.).is_err());
        assert!(viewport(f64::NAN, 1., 1.).is_err());
        Ok(())
    }
}
