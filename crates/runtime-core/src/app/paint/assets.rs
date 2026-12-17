use std::{
    cell::{Cell, Ref, RefCell},
    collections::{HashMap, VecDeque},
    io::Cursor,
    path::Path,
    rc::{Rc, Weak},
    sync::{Arc, mpsc},
};

use anyrender::PaintScene;
use base64::{Engine, engine::general_purpose::STANDARD};
use image::{ImageFormat, ImageReader, Limits};
use kurbo::{Affine, BezPath, Cap, Circle, Join, Rect, Stroke};
use peniko::{Blob, Color, Fill, ImageAlphaType, ImageBrush, ImageData};
use taffy::geometry::Size;

use super::AA;
use crate::resources::{FileRead, ProjectResources};
use crate::time::{Duration, Instant};

const MAX_SOURCE: usize = 16 * 1024 * 1024;
const MAX_IN_FLIGHT: usize = 8;
const CACHE_BYTES: usize = 48 * 1024 * 1024;
const CACHE_ENTRIES: usize = 128;
const ICONS: &[&str] = &[
    "check",
    "check_small",
    "chevron_up",
    "chevron_left",
    "arrow_up",
    "arrow_down",
    "more_horizontal",
    "settings",
    "sliders",
    "calendar",
    "clock",
    "palette",
    "sparkles",
    "copy",
    "trash",
    "edit",
    "external_link",
    "plus",
    "close",
    "search",
    "chevron_down",
    "chevron_right",
    "menu",
    "image",
    "sun",
    "moon",
    "info",
    "warning",
    "circle",
    "folder",
    "download",
    "file",
    "type",
];

pub(in crate::app) enum Asset {
    Raster(ImageBrush, Size<f32>),
    Icon(&'static str),
    Missing,
}

pub(super) struct AssetSlot {
    pub source: Arc<str>,
    ticket: u64,
    touched: Cell<u64>,
    result: RefCell<Option<Asset>>,
    svg_input: Option<ImageInput>,
    bucket: Cell<u32>,
    queued: Cell<bool>,
    pub revision: Cell<u32>,
}

impl AssetSlot {
    pub fn ready(&self) -> Option<Ref<'_, Asset>> {
        Ref::filter_map(self.result.borrow(), |v| {
            v.as_ref().filter(|asset| !matches!(asset, Asset::Missing))
        })
        .ok()
    }

    pub(super) fn is_svg(&self) -> bool {
        self.svg_input.is_some()
    }

    pub fn completed(&self) -> bool {
        self.result.borrow().is_some()
    }

    fn finish(&self, asset: Asset) {
        if !self.completed() || !matches!(asset, Asset::Missing) {
            self.result.replace(Some(asset));
            self.revision.set(self.revision.get() + 1);
        }
    }

    fn size_in_cache(&self) -> usize {
        self.source.len()
            + match self.ready().as_deref() {
                Some(Asset::Raster(image, _)) => {
                    image.image.width as usize * image.image.height as usize * 4
                }
                _ => 0,
            }
    }
}

#[derive(Clone)]
enum ImageInput {
    Bundled(Arc<Vec<u8>>),
    DataUri,
    Local(FileRead),
}

type SvgFont = Arc<dyn AsRef<[u8]> + Send + Sync>;
type SvgFonts = Arc<[SvgFont]>;

struct Job {
    bucket: u32,
    ticket: u64,
    source: Arc<str>,
    input: ImageInput,
    svg_fonts: Option<SvgFonts>,
}

type Decoded = (Arc<str>, u64, Asset);

impl Job {
    fn decode(self, svg: &mut Option<SvgContext>) -> Decoded {
        let image = load_image(&self, svg).unwrap_or(Asset::Missing);
        (self.source, self.ticket, image)
    }
}

#[cfg(not(target_arch = "wasm32"))]
struct AssetDecoder {
    queue: mpsc::Sender<Job>,
    completed: mpsc::Receiver<Decoded>,
}

#[cfg(not(target_arch = "wasm32"))]
impl AssetDecoder {
    fn submit(&mut self, job: Job) -> bool {
        self.queue.send(job).is_ok()
    }

    fn receive(&mut self) -> Result<Decoded, mpsc::TryRecvError> {
        self.completed.try_recv()
    }

    fn start() -> Option<Self> {
        let (queue, jobs) = mpsc::channel::<Job>();
        let (finished, completed) = mpsc::channel();
        std::thread::Builder::new()
            .name("glui-assets".into())
            .spawn(move || {
                let mut svg = None;
                while let Ok(job) = jobs.recv() {
                    if finished.send(job.decode(&mut svg)).is_err() {
                        break;
                    }
                }
            })
            .ok()?;
        Some(Self { queue, completed })
    }
}

#[cfg(target_arch = "wasm32")]
type AssetDecoder = InlineDecoder;

// The cache's in-flight limit also bounds synchronous work per dispatch.
#[cfg(any(target_arch = "wasm32", test))]
struct InlineDecoder {
    svg: Option<SvgContext>,
    completed: VecDeque<Decoded>,
}

#[cfg(any(target_arch = "wasm32", test))]
impl InlineDecoder {
    fn start() -> Option<Self> {
        Some(Self {
            svg: None,
            completed: VecDeque::new(),
        })
    }

    fn submit(&mut self, job: Job) -> bool {
        self.completed.push_back(job.decode(&mut self.svg));
        true
    }

    fn receive(&mut self) -> Result<Decoded, mpsc::TryRecvError> {
        self.completed.pop_front().ok_or(mpsc::TryRecvError::Empty)
    }
}

/// Window-local cache: package names cannot alias another window's asset bytes.
/// Completed entries stay reusable after the last node releases them, within the
/// inactive cache budget. Requests for the same key share one in-flight decode.
pub(super) struct AssetCache {
    resources: Arc<ProjectResources>,
    entries: HashMap<Arc<str>, Rc<AssetSlot>>,
    queued: VecDeque<(Weak<AssetSlot>, ImageInput)>,
    worker: Option<AssetDecoder>,
    serial: u64,
    in_flight: usize,
    svg_fonts: Option<SvgFonts>,
}

impl AssetCache {
    pub(super) fn new(resources: Arc<ProjectResources>) -> Self {
        Self {
            resources,
            entries: HashMap::new(),
            queued: VecDeque::new(),
            worker: None,
            serial: 0,
            in_flight: 0,
            svg_fonts: None,
        }
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.queued.clear();
        self.svg_fonts = None;
    }

    pub(super) fn refresh_fonts(&mut self, site: &[Blob<u8>]) {
        // Re-request with fresh tickets so outstanding decodes cannot overwrite new text.
        self.entries.retain(|_, slot| !slot.is_svg());
        self.svg_fonts = Some(self.font_sources(site));
    }

    fn font_sources(&self, site: &[Blob<u8>]) -> SvgFonts {
        self.resources
            .fonts()
            .into_iter()
            .map(|font| font as SvgFont)
            .chain(site.iter().map(|font| Arc::new(font.clone()) as SvgFont))
            .collect()
    }

    pub fn request(&mut self, name: &str) -> Rc<AssetSlot> {
        self.serial += 1;
        if let Some(slot) = self.entries.get(name) {
            slot.touched.set(self.serial);
            return slot.clone();
        }
        let source: Arc<str> = Arc::from(name);
        let icon = name.strip_prefix("icon:");
        let svg = name.starts_with("data:image/svg+xml;")
            || Path::new(name)
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("svg"));
        // Keep the original capability for asynchronous SVG resolution upgrades.
        let input = if icon.is_some() {
            None
        } else if let Some(path) = name.strip_prefix("asset:") {
            self.resources.bytes(path).map(ImageInput::Bundled)
        } else if name.starts_with("data:") {
            Some(ImageInput::DataUri)
        } else {
            self.resources.read_file(&source).map(ImageInput::Local)
        };
        let slot = Rc::new(AssetSlot {
            source: source.clone(),
            ticket: self.serial,
            touched: Cell::new(self.serial),
            result: RefCell::default(),
            svg_input: if svg { input.clone() } else { None },
            bucket: Cell::new(64),
            queued: Cell::new(input.is_some()),
            revision: Cell::new(0),
        });
        if let Some(input) = input {
            self.queued.push_back((Rc::downgrade(&slot), input));
        } else {
            let icon = icon.and_then(|name| ICONS.iter().find(|&&icon| icon == name));
            slot.finish(icon.map_or(Asset::Missing, |name| Asset::Icon(name)));
        }
        self.entries.insert(source, slot.clone());
        slot
    }

    pub fn request_resolution(&mut self, slot: &Rc<AssetSlot>, rect: Rect, transform: Affine) {
        let Some(input) = &slot.svg_input else { return };
        let [a, b, ..] = transform.as_coeffs();
        let pixels = (rect.width().max(rect.height()) * a.hypot(b))
            .ceil()
            .clamp(1., 2048.) as u32;
        let bucket = pixels.next_power_of_two();
        if bucket <= slot.bucket.get() {
            return;
        }
        slot.bucket.set(bucket);
        // Coalesce simultaneous uses at different sizes before dispatch.
        if !slot.queued.replace(true) {
            self.queued.push_back((Rc::downgrade(slot), input.clone()));
        }
    }

    pub fn deadline(&self) -> Option<Instant> {
        (self.in_flight != 0 || !self.queued.is_empty())
            .then(|| Instant::now() + Duration::from_millis(12))
    }

    pub fn poll(&mut self) -> bool {
        if self.in_flight == 0 && self.queued.is_empty() {
            return false;
        }
        let mut changed = false;
        if let Some(worker) = &mut self.worker {
            loop {
                match worker.receive() {
                    Ok((source, ticket, asset)) => {
                        self.in_flight -= 1;
                        if let Some(slot) = self.entries.get(&source)
                            && slot.ticket == ticket
                        {
                            changed |= Rc::strong_count(slot) > 1;
                            slot.finish(asset);
                        }
                    }
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        self.in_flight = 0;
                        for slot in self.entries.values() {
                            if !slot.completed() {
                                slot.finish(Asset::Missing);
                                changed |= Rc::strong_count(slot) > 1;
                            }
                        }
                        self.queued.clear();
                        self.worker = None;
                        break;
                    }
                }
            }
        }
        self.trim();
        self.start_pending();
        changed
    }

    pub fn start_pending(&mut self) {
        while self.in_flight < MAX_IN_FLIGHT {
            let Some((queued, input)) = self.queued.pop_front() else {
                break;
            };
            let Some(slot) = queued.upgrade() else {
                continue;
            };
            slot.queued.set(false);
            if self.worker.is_none() {
                self.worker = AssetDecoder::start();
            }
            let svg_fonts = slot.svg_input.is_some().then(|| {
                if self.svg_fonts.is_none() {
                    self.svg_fonts = Some(self.font_sources(&[]));
                }
                self.svg_fonts.as_ref().unwrap().clone()
            });
            if self.worker.as_mut().is_some_and(|worker| {
                worker.submit(Job {
                    bucket: slot.bucket.get(),
                    ticket: slot.ticket,
                    source: slot.source.clone(),
                    input,
                    svg_fonts,
                })
            }) {
                self.in_flight += 1;
            } else {
                slot.finish(Asset::Missing);
            }
        }
    }

    pub fn trim(&mut self) {
        let mut inactive = 0;
        let mut bytes = 0;
        for slot in self
            .entries
            .values()
            .filter(|slot| Rc::strong_count(slot) == 1)
        {
            inactive += 1;
            bytes += slot.size_in_cache();
        }
        if inactive <= CACHE_ENTRIES && bytes <= CACHE_BYTES {
            return;
        }
        let mut lru: Vec<_> = self
            .entries
            .iter()
            .filter(|(_, slot)| Rc::strong_count(slot) == 1)
            .map(|(key, slot)| (slot.touched.get(), key.clone(), slot.size_in_cache()))
            .collect();
        lru.sort_unstable_by_key(|entry| entry.0);
        for (_, key, cost) in lru {
            self.entries.remove(&key);
            inactive -= 1;
            bytes -= cost;
            if inactive <= CACHE_ENTRIES && bytes <= CACHE_BYTES {
                break;
            }
        }
        self.queued.retain(|(slot, _)| slot.strong_count() != 0);
    }
}

impl Asset {
    pub fn size(&self, scale: f32, text_size: f32) -> Size<f32> {
        match self {
            Asset::Raster(_, size) => {
                let (w, h) = (size.width, size.height);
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

    pub fn draw(
        &self,
        target: &mut impl PaintScene,
        rect: Rect,
        transform: Affine,
        ink: Color,
        scale: f64,
    ) {
        match self {
            Asset::Raster(image, _) => draw_image(target, image, rect, transform),
            Asset::Icon(name) => draw_icon(target, name, rect, transform, ink, scale),
            Asset::Missing => (),
        }
    }
}

pub(super) fn draw_image(
    target: &mut impl PaintScene,
    image: &ImageBrush,
    rect: Rect,
    transform: Affine,
) {
    let width = f64::from(image.image.width);
    let height = f64::from(image.image.height);
    let fit = (rect.width() / width).min(rect.height() / height);
    let origin = rect.center().to_vec2() - kurbo::Vec2::new(width * fit, height * fit) / 2.0;
    target.draw_image(
        image.as_ref(),
        transform * Affine::translate(origin) * Affine::scale(fit),
    );
}

type SvgContext = (SvgFonts, resvg::usvg::Options<'static>);

fn load_image(job: &Job, svg: &mut Option<SvgContext>) -> Option<Asset> {
    let owned;
    let (bytes, mime) = match &job.input {
        ImageInput::Bundled(bytes) => (bytes.as_slice(), None),
        ImageInput::DataUri => {
            let data = job.source.strip_prefix("data:")?;
            let (mime, payload) = data.split_once(',')?;
            if payload.len() > MAX_SOURCE {
                return None;
            }
            let mime = mime.strip_suffix(";base64")?;
            owned = STANDARD.decode(payload).ok()?;
            (owned.as_slice(), Some(mime))
        }
        ImageInput::Local(file) => {
            owned = file.read(MAX_SOURCE)?;
            (owned.as_slice(), None)
        }
    };
    if bytes.len() > MAX_SOURCE {
        return None;
    }

    let format = match mime {
        Some("image/png") => Some(ImageFormat::Png),
        Some("image/jpeg") => Some(ImageFormat::Jpeg),
        Some("image/webp") => Some(ImageFormat::WebP),
        Some("image/svg+xml") => None,
        Some(_) => return None,
        None => image::guess_format(bytes).ok(),
    };
    if let Some(format) = format {
        if !matches!(
            format,
            ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP
        ) {
            return None;
        }
        let mut limits = Limits::default();
        limits.max_image_width = Some(4096);
        limits.max_image_height = Some(4096);
        limits.max_alloc = Some(64 * 1024 * 1024);
        let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
        reader.limits(limits);
        let image = reader.decode().ok()?.into_rgba8();
        let (width, height) = image.dimensions();
        return Some(raster(
            image.into_raw(),
            width,
            height,
            width as f32,
            height as f32,
            ImageAlphaType::Alpha,
        ));
    }
    let path = Path::new(job.source.as_ref());
    if mime != Some("image/svg+xml")
        && !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("svg"))
    {
        return None;
    }

    let fonts = job.svg_fonts.as_ref()?;
    if !svg
        .as_ref()
        .is_some_and(|(current, _)| Arc::ptr_eq(current, fonts))
    {
        let mut options = resvg::usvg::Options::default();
        // A document can embed images but cannot extend the read scope by
        // referencing local files or URLs from inside its markup.
        options.image_href_resolver.resolve_string = Box::new(|_, _| None);
        let database = options.fontdb_mut();
        for font in fonts
            .iter()
            .filter(|font| font.as_ref().as_ref().len() <= MAX_SOURCE)
        {
            database.load_font_source(resvg::usvg::fontdb::Source::Binary(font.clone()));
        }
        #[cfg(feature = "system-fonts")]
        database.load_system_fonts();
        *svg = Some((fonts.clone(), options));
    }
    let (_, options) = svg.as_ref()?;
    let tree = resvg::usvg::Tree::from_data(bytes, options).ok()?;
    let (w, h) = (tree.size().width(), tree.size().height());
    let zoom = job.bucket as f32 / w.max(h);
    let width = (w * zoom).ceil().min(2048.) as u32;
    let height = (h * zoom).ceil().min(2048.) as u32;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(width, height)?;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(zoom, zoom),
        &mut pixmap.as_mut(),
    );
    Some(raster(
        pixmap.take(),
        width,
        height,
        w,
        h,
        ImageAlphaType::AlphaPremultiplied,
    ))
}

fn raster(
    bytes: Vec<u8>,
    width: u32,
    height: u32,
    natural_width: f32,
    natural_height: f32,
    alpha_type: ImageAlphaType,
) -> Asset {
    Asset::Raster(
        ImageBrush::new(ImageData {
            data: Blob::new(Arc::new(bytes)),
            format: peniko::ImageFormat::Rgba8,
            alpha_type,
            width,
            height,
        }),
        Size {
            width: natural_width,
            height: natural_height,
        },
    )
}

fn draw_icon<T: PaintScene>(
    target: &mut T,
    name: &str,
    rect: Rect,
    transform: Affine,
    ink: Color,
    scale: f64,
) {
    let size = rect.width().min(rect.height());
    let t = transform
        * Affine::translate(rect.center().to_vec2())
        * Affine::scale(size / 24.0)
        * Affine::translate((-12.0, -12.0));
    let logical = size / scale;
    let stroke =
        Stroke::new((1.125 + logical / 40.).clamp(1.5, 1.75) * 24. / logical.clamp(14., 24.))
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
        "check_small" => line(&[(6., 12.), (10., 16.), (18., 8.)]),
        "chevron_left" => line(&[(15., 5.5), (8.5, 12.), (15., 18.5)]),
        "chevron_up" => line(&[(5.5, 15.), (12., 8.5), (18.5, 15.)]),
        "arrow_up" | "arrow_down" => {
            let (tip, end) = if name == "arrow_up" {
                (4., 20.)
            } else {
                (20., 4.)
            };
            line(&[(12., end), (12., tip)]);
            let y = tip + (end - tip) * 0.4;
            line(&[(5.5, y), (12., tip), (18.5, y)]);
        }
        "more_horizontal" => {
            for x in [5., 12., 19.] {
                target.fill(
                    Fill::NonZero,
                    t,
                    ink,
                    None,
                    &Circle::new((x, 12.), 1.55),
                    AA,
                );
            }
        }
        "settings" => {
            circle(target, (12., 12.), 3.);
            for i in 0..8 {
                let (s, c) = (f64::from(i) * std::f64::consts::FRAC_PI_4).sin_cos();
                let p = |x: f64, y: f64| (12. + x * c - y * s, 12. + x * s + y * c);
                line(&[
                    p(6.7, -2.78),
                    p(7., -2.),
                    p(9.5, -1.5),
                    p(9.5, 1.5),
                    p(7., 2.),
                    p(6.7, 2.78),
                ]);
            }
        }
        "sliders" => {
            for (x, y) in [(8., 5.), (16., 12.), (10., 19.)] {
                circle(target, (x, y), 2.);
                line(&[(3., y), (x - 2., y)]);
                line(&[(x + 2., y), (21., y)]);
            }
        }
        "calendar" => {
            target.stroke(
                &stroke,
                t,
                ink,
                None,
                &Rect::new(3.5, 5., 20.5, 21.).to_rounded_rect(2.),
                AA,
            );
            line(&[(4., 10.), (20., 10.)]);
            for x in [8., 16.] {
                line(&[(x, 3.), (x, 7.)]);
            }
        }
        "clock" => {
            circle(target, (12., 12.), 9.);
            line(&[(12., 6.5), (12., 12.), (16., 14.)]);
        }
        "palette" => {
            for p in [(7., 11.), (10., 7.), (15., 7.5), (17.5, 11.)] {
                target.fill(Fill::NonZero, t, ink, None, &Circle::new(p, 1.15), AA);
            }
            path.move_to((12., 21.));
            path.curve_to((0., 21.), (0., 3.), (12., 3.));
            path.curve_to((22., 3.), (24., 15.), (17., 15.));
            path.curve_to((9., 14.), (17., 21.), (12., 21.));
            path.close_path();
        }
        "sparkles" => {
            for (x, y, r) in [(10., 14., 7.), (18., 5., 3.)] {
                let d = r * 0.26;
                line(&[
                    (x, y - r),
                    (x + d, y - d),
                    (x + r, y),
                    (x + d, y + d),
                    (x, y + r),
                    (x - d, y + d),
                    (x - r, y),
                    (x - d, y - d),
                    (x, y - r),
                ]);
            }
        }
        "copy" => {
            target.stroke(
                &stroke,
                t,
                ink,
                None,
                &Rect::new(8., 8., 21., 21.).to_rounded_rect(2.),
                AA,
            );
            line(&[(5., 16.), (3., 16.), (3., 3.), (16., 3.), (16., 5.)]);
        }
        "trash" => {
            line(&[(3., 6.), (21., 6.)]);
            line(&[(9., 6.), (9., 3.), (15., 3.), (15., 6.)]);
            line(&[(5., 6.), (6.5, 21.), (17.5, 21.), (19., 6.)]);
            for x in [10., 14.] {
                line(&[(x, 10.), (x, 17.)]);
            }
        }
        "edit" => {
            line(&[
                (3., 21.),
                (4., 16.),
                (17., 3.),
                (21., 7.),
                (8., 20.),
                (3., 21.),
            ]);
            line(&[(14., 6.), (18., 10.)]);
        }
        "external_link" => {
            line(&[(10., 5.), (4., 5.), (4., 20.), (19., 20.), (19., 14.)]);
            line(&[(10., 14.), (21., 3.)]);
            line(&[(14., 3.), (21., 3.), (21., 10.)]);
        }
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
        "folder" => line(&[
            (3.0, 19.0),
            (3.0, 5.5),
            (10.0, 5.5),
            (12.0, 8.0),
            (21.0, 8.0),
            (21.0, 19.0),
            (3.0, 19.0),
        ]),
        "download" => {
            line(&[(12.0, 4.0), (12.0, 14.5)]);
            line(&[(7.8, 10.4), (12.0, 14.5), (16.2, 10.4)]);
            line(&[(4.0, 15.5), (4.0, 20.0), (20.0, 20.0), (20.0, 15.5)]);
        }
        "file" => {
            line(&[
                (6.0, 20.5),
                (6.0, 3.5),
                (14.0, 3.5),
                (18.5, 8.0),
                (18.5, 20.5),
                (6.0, 20.5),
            ]);
            line(&[(13.8, 3.6), (13.8, 8.3), (18.1, 8.3)]);
            line(&[(9.0, 13.0), (15.5, 13.0)]);
            line(&[(9.0, 16.5), (15.5, 16.5)]);
        }
        "type" => {
            line(&[(4.0, 7.0), (4.0, 4.5), (20.0, 4.5), (20.0, 7.0)]);
            line(&[(12.0, 4.5), (12.0, 19.5)]);
            line(&[(8.5, 19.5), (15.5, 19.5)]);
        }
        _ => (),
    }
    if !path.elements().is_empty() {
        target.stroke(&stroke, t, ink, None, &path, AA);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiny_svg_rasterizes_to_display_bucket_without_changing_intrinsic_size() {
        let bytes = br#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><circle cx="8" cy="8" r="6"/></svg>"#;
        let job = Job {
            bucket: 512,
            ticket: 1,
            source: Arc::from("tiny.svg"),
            input: ImageInput::Bundled(Arc::new(bytes.to_vec())),
            svg_fonts: Some(Arc::from([])),
        };
        let Some(Asset::Raster(brush, size)) = load_image(&job, &mut None) else {
            panic!()
        };
        assert_eq!(size.width, 16.);
        assert_eq!(brush.image.width, 512);
    }

    #[test]
    fn bundled_images_decode_pixels_and_preserve_transparency() {
        const VARIANTS: [(&str, &[u8], bool); 4] = [
            (
                "png",
                include_bytes!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../../examples/priv/assets/tidal-chart.png"
                )),
                true,
            ),
            (
                "jpg",
                include_bytes!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../../examples/priv/assets/tidal-chart.jpg"
                )),
                false,
            ),
            (
                "webp",
                include_bytes!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../../examples/priv/assets/tidal-chart.webp"
                )),
                true,
            ),
            (
                "svg",
                include_bytes!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../../examples/priv/assets/tidal-chart.svg"
                )),
                true,
            ),
        ];
        let mut decoder = InlineDecoder::start().unwrap();
        for (format, bytes, transparent) in VARIANTS {
            let job = Job {
                bucket: 1024,
                ticket: 1,
                source: Arc::from(format!("asset:assets/tidal-chart.{format}")),
                input: ImageInput::Bundled(Arc::new(bytes.to_vec())),
                svg_fonts: Some(Arc::from([])),
            };
            assert!(decoder.submit(job));
            let (_, _, Asset::Raster(brush, logical)) = decoder.receive().unwrap() else {
                panic!("{format} failed to decode");
            };
            let image = brush.image;
            let sample = |x: usize, y: usize| {
                let byte = (y * image.width as usize + x) * 4;
                &image.data.data()[byte..byte + 4]
            };
            assert_eq!(
                logical,
                Size {
                    width: 720.0,
                    height: 320.0
                }
            );
            assert_eq!(
                sample(0, 0)[3],
                if transparent { 0 } else { 255 },
                "{format}"
            );
            let sea = sample(image.width as usize / 2, image.height as usize * 7 / 8);
            assert!(
                i16::from(sea[1]) - i16::from(sea[0]) > 20 && sea[3] >= 250,
                "{format}: {sea:?}"
            );
        }
    }
}
