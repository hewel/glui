//! Opt-in, per-window timings. The endpoint is the native renderer returning,
//! not compositor scanout. Keep only the oldest pending input in each frame.
use crate::time::{Duration, Instant};

use winit::event::WindowEvent;

use crate::app::{FrameProfile, Stage::*, profile::StageCounters};
use serde_json::{Value, json};

const LONG: usize = 2048;

// The window samples percentiles; smoke reads a single frame. Keep their
// exclusive stage names and work counters identical.
type Metric = fn(&StageCounters) -> u64;

pub(in crate::app) fn update_nested<T: serde::Serialize>(
    mut metric: impl FnMut(Metric) -> T,
) -> Value {
    json!({
        "slot_eval_us":metric(|c| c.us(SlotEval)),
        "row_eval_us":metric(|c| c.us(RowEval)),
        "style_decode_us":metric(|c| c.us(StyleDecode)),
        "fragment_us":metric(|c| c.us(Fragment)),
        "scene_commit_us":metric(|c| c.us(SceneCommit))
    })
}

pub(in crate::app) fn layout_nested<T: serde::Serialize>(
    mut metric: impl FnMut(Metric) -> T,
) -> Value {
    json!({
        "tree_sync_us":metric(|c| c.us(TreeSync)),
        "tree_teardown_us":metric(|c| c.us(TreeTeardown)),
        "refresh_us":metric(|c| c.us(Refresh)),
        "style_us":metric(|c| c.us(Style)),
        "text_build_us":metric(|c| c.us(TextBuild)),
        "taffy_us":metric(|c| c.us(Taffy)),
        "text_measure_us":metric(|c| c.us(TextMeasure)),
        "text_fit_us":metric(|c| c.us(TextFit)),
        "geometry_us":metric(|c| c.us(Geometry)),
        "visibility_us":metric(|c| c.us(Visibility)),
        "paint_prep_us":metric(|c| c.us(PaintPrep))
    })
}

pub(in crate::app) fn fragment_commit<T: serde::Serialize>(
    mut metric: impl FnMut(Metric) -> T,
) -> Value {
    json!({
        "in_place":metric(|c| c.in_place),
        "full_replace":metric(|c| c.full_replace),
        "retained_tail":metric(|c| c.retained_tail),
        "pure_reorder":metric(|c| c.pure_reorder),
        "mixed_structural":metric(|c| c.mixed_structural),
        "reorder_with_placed_shell":metric(|c| c.reorder_with_placed_shell),
        "max_old_len":metric(|c| c.max_old_len),
        "max_new_len":metric(|c| c.max_new_len),
        "max_retained_ranges":metric(|c| c.max_retained_ranges),
        "placed_nodes":metric(|c| c.placed_nodes),
        "retained_nodes":metric(|c| c.retained_nodes),
        "commit_scratch_bytes":metric(|c| c.commit_scratch_bytes)
    })
}

pub(in crate::app) fn painter_sync<T: serde::Serialize>(
    mut metric: impl FnMut(Metric) -> T,
) -> Value {
    json!({
        "live_before":metric(|c| c.sync_live_before),
        "removed":metric(|c| c.sync_removed),
        "reused":metric(|c| c.sync_reused),
        "inserted":metric(|c| c.sync_inserted),
        "peak_union":metric(|c| c.sync_peak_union),
        "peak_live":metric(|c| c.sync_peak_live),
        "nodes_cap_before":metric(|c| c.sync_cap_before),
        "nodes_cap_after_remove":metric(|c| c.sync_cap_after_remove),
        "nodes_cap_after_insert":metric(|c| c.sync_cap_after_insert),
        "taffy_len":metric(|c| c.sync_taffy_len),
        "taffy_rebuilt":metric(|c| c.sync_taffy_rebuilt),
        "children_detached":metric(|c| c.children_detached),
        "children_attached":metric(|c| c.children_attached),
        "styles_written":metric(|c| c.styles_written),
        "explicit_dirty_marks":metric(|c| c.explicit_dirty_marks)
    })
}

pub(in crate::app) fn layout_work<T: serde::Serialize>(
    mut metric: impl FnMut(Metric) -> T,
) -> Value {
    json!({
        "taffy_solves":metric(|c| c.taffy_solves),
        "unrounded_writes":metric(|c| c.unrounded_writes),
        "changed_layouts":metric(|c| c.changed_layouts),
        "rounded_nodes":metric(|c| c.rounded_nodes),
        "geometry_visits":metric(|c| c.geometry_visits),
        "anchor_second_passes":metric(|c| c.anchor_second_passes),
        "refresh_visits":metric(|c| c.refresh_visits),
        "style_cache_hits":metric(|c| c.style_cache_hits),
        "style_cache_misses":metric(|c| c.style_cache_misses),
        "style_cache_bypasses":metric(|c| c.style_cache_bypasses),
        "style_cache_saturated":metric(|c| c.style_cache_saturated),
        "text_detachments":metric(|c| c.text_detachments),
        "text_intrinsic_probes":metric(|c| c.text_intrinsic_probes),
        "text_expensive_measures":metric(|c| c.text_expensive_measures),
        "text_ellipsis_created":metric(|c| c.text_ellipsis_created)
    })
}

pub(in crate::app) fn work<T: serde::Serialize>(mut metric: impl FnMut(Metric) -> T) -> Value {
    json!({
        "rows_created":metric(|c| c.rows_created),
        "rows_reused":metric(|c| c.rows_reused),
        "rows_removed":metric(|c| c.rows_removed),
        "nodes_created":metric(|c| c.nodes_created),
        "nodes_removed":metric(|c| c.nodes_removed),
        "styles_decoded":metric(|c| c.styles_decoded),
        "styles_intern_hits":metric(|c| c.styles_intern_hits),
        "nodes_styled":metric(|c| c.nodes_styled),
        "nodes_style_changed":metric(|c| c.nodes_style_changed),
        "text_shaped":metric(|c| c.text_shaped),
        "text_cache_hits":metric(|c| c.text_cache_hits),
        "text_measured":metric(|c| c.text_measured),
        "text_fitted":metric(|c| c.text_fitted),
        "text_ellipsized":metric(|c| c.text_ellipsized)
    })
}

#[derive(Clone, Copy)]
struct Sample {
    frame: Duration,
    input: Option<Duration>,
    stages: StageCounters,
}

#[derive(Default)]
struct Reliability {
    skipped_frames: u64,
    skipped_duration: Duration,
    device_losses: u64,
    cpu_fallbacks: u64,
}

#[derive(Debug, PartialEq, serde::Serialize)]
struct Stats {
    samples: usize,
    p50: u64,
    p95: u64,
    p99: u64,
    max: u64,
}

fn stats(values: &mut [u64]) -> Option<Stats> {
    values.sort_unstable();
    let max = *values.last()?;
    let samples = values.len();
    let rank = |p: usize| values[(samples * p).div_ceil(100) - 1];
    Some(Stats {
        samples,
        p50: rank(50),
        p95: rank(95),
        p99: rank(99),
        max,
    })
}

const BATCH: usize = 120;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Summary {
    Text,
    Json,
    Off,
}

fn modes(perf: Option<&str>, frames: Option<&str>) -> Option<(Summary, bool)> {
    let summary = match perf {
        Some("1") => Summary::Text,
        Some("json") => Summary::Json,
        _ => Summary::Off,
    };
    let frames = perf == Some("frames") || frames == Some("1");
    (summary != Summary::Off || frames).then_some((summary, frames))
}

fn timestamp_ns() -> u64 {
    #[cfg(target_os = "linux")]
    {
        // Match compositor traces rather than using a process-relative epoch.
        let mut ts = libc::timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        // SAFETY: ts is writable and CLOCK_MONOTONIC is a Linux system clock.
        if unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut ts) } == 0 {
            return ts.tv_sec as u64 * 1_000_000_000 + ts.tv_nsec as u64;
        }
    }
    static START: std::sync::LazyLock<Instant> = std::sync::LazyLock::new(Instant::now);
    START.elapsed().as_nanos() as u64
}

fn frame_json(
    window: &str,
    seq: u64,
    ts_ns: u64,
    backend: &str,
    (width, height, scale): (u32, u32, f64),
    stages: &StageCounters,
) -> Value {
    json!({
        "type": "frame", "window": window, "seq": seq, "ts_ns": ts_ns,
        "backend": backend,
        "width": width, "height": height, "scale": scale,
        "update_us": stages.us(Update), "layout_us": stages.us(Layout),
        "acquire_us": stages.us(Acquire), "scene_encode_us": stages.us(SceneEncode),
        "render_submit_us": stages.us(RenderSubmit), "present_return_us": stages.us(PresentReturn),
        "cpu_present_us": stages.us(CpuPresent),
    })
}

pub(in crate::app) struct Metrics {
    window: String,
    pub(in crate::app) backend: Option<&'static str>,
    pending: Option<Instant>,
    pub(super) profile: FrameProfile,
    summary_mode: Summary,
    frames: bool,
    pub(super) surface: (u32, u32, f64),
    batch: Vec<Sample>,
    steady: Vec<Sample>,
    cursor: usize,
    cold: Option<Duration>,
    reliability: Reliability,
}

impl Metrics {
    pub(super) fn from_env(window: &str) -> Option<Self> {
        let (summary, frames) = modes(
            std::env::var("GLUI_PERF").ok().as_deref(),
            std::env::var("GLUI_PERF_FRAMES").ok().as_deref(),
        )?;
        Some(Self::new(window, summary, frames))
    }

    fn new(window: &str, summary_mode: Summary, frames: bool) -> Self {
        let collect = summary_mode != Summary::Off;
        Self {
            window: window.into(),
            backend: None,
            pending: None,
            profile: FrameProfile::enabled(),
            summary_mode,
            frames,
            surface: (0, 0, 1.0),
            batch: Vec::with_capacity(if collect { BATCH } else { 0 }),
            steady: Vec::with_capacity(if collect { LONG } else { 0 }),
            cursor: 0,
            cold: None,
            reliability: Reliability::default(),
        }
    }

    pub(super) fn received(&self, event: &WindowEvent) -> Option<Instant> {
        (self.pending.is_none()
            && matches!(
                event,
                WindowEvent::PointerEntered { .. }
                    | WindowEvent::PointerLeft { .. }
                    | WindowEvent::PointerMoved { .. }
                    | WindowEvent::PointerButton { .. }
                    | WindowEvent::MouseWheel { .. }
                    | WindowEvent::PinchGesture { .. }
                    | WindowEvent::KeyboardInput { .. }
                    | WindowEvent::Ime(_)
            ))
        .then(Instant::now)
    }

    pub(super) fn queue_input(&mut self, received: Instant) {
        self.pending.get_or_insert(received);
    }

    pub(super) fn backend(&mut self, gpu: bool) {
        let backend = if gpu { "gpu" } else { "cpu" };
        if self.backend != Some(backend) {
            self.flush();
            self.backend = Some(backend);
            if self.summary_mode == Summary::Text {
                eprintln!("Glui perf: {:?} renderer={backend}", self.window);
            }
        }
    }

    #[cfg(feature = "gpu")]
    pub(super) fn skipped(&mut self, elapsed: Duration) {
        self.reliability.skipped_frames += 1;
        self.reliability.skipped_duration += elapsed;
        self.profile.take();
    }

    pub(super) fn presented(&mut self, backend: &'static str, started: Instant, finished: Instant) {
        let stages = self.profile.take();
        if self.frames {
            use std::sync::atomic::{AtomicU64, Ordering};
            static SEQ: AtomicU64 = AtomicU64::new(1);
            let seq = SEQ.fetch_add(1, Ordering::Relaxed);
            crate::app::telemetry::emit(frame_json(
                &self.window,
                seq,
                timestamp_ns(),
                backend,
                self.surface,
                &stages,
            ));
        }
        self.backend(backend != "cpu");
        let input = self.pending.take();
        if self.summary_mode == Summary::Off {
            return;
        }
        let sample = Sample {
            frame: finished - started,
            input: input.map(|received| finished - received),
            stages,
        };
        if self.cold.is_none() {
            self.cold = Some(sample.frame);
        } else if self.steady.len() < LONG {
            self.steady.push(sample);
        } else {
            self.steady[self.cursor] = sample;
            self.cursor = (self.cursor + 1) % LONG;
        }
        self.batch.push(sample);
        if self.batch.len() == BATCH {
            self.report_batch();
        }
    }

    fn report_batch(&mut self) {
        if self.batch.is_empty() {
            return;
        }
        let backend = self.backend.unwrap();
        let mut values: Vec<_> = self
            .batch
            .iter()
            .map(|s| s.frame.as_micros() as u64)
            .collect();
        let frame = stats(&mut values).unwrap();
        values.clear();
        values.extend(
            self.batch
                .iter()
                .filter_map(|s| s.input.map(|d| d.as_micros() as u64)),
        );
        let input = stats(&mut values);
        if self.summary_mode == Summary::Json {
            crate::app::telemetry::emit(json!({
                "type":"batch", "window":self.window,
                "backend":backend,"frame_us":frame,"input_us":input
            }));
        } else {
            let ms = |us: u64| us as f64 / 1000.;
            eprint!(
                "Glui perf: {:?} renderer={backend} frames={} frame_ms p50={:.2} p95={:.2}",
                self.window,
                frame.samples,
                ms(frame.p50),
                ms(frame.p95)
            );
            if let Some(input) = input {
                eprintln!(
                    " input_frames={} input_ms p50={:.2} p95={:.2}",
                    input.samples,
                    ms(input.p50),
                    ms(input.p95)
                );
            } else {
                eprintln!(" input_frames=0");
            }
        }
        self.batch.clear();
    }

    pub(in crate::app) fn summary(&self, backend: &str) -> Value {
        let mut values: Vec<_> = self
            .steady
            .iter()
            .map(|s| s.frame.as_micros() as u64)
            .collect();
        let frame = stats(&mut values);
        values.clear();
        values.extend(
            self.steady
                .iter()
                .filter_map(|s| s.input.map(|d| d.as_micros() as u64)),
        );
        let input = stats(&mut values);
        let mut metric = |get: Metric| {
            values.clear();
            values.extend(self.steady.iter().map(|s| get(&s.stages)));
            stats(&mut values).map(|s| json!({"p50":s.p50,"p95":s.p95}))
        };
        let r = &self.reliability;
        json!({
            "type":"steady", "window":self.window, "backend":backend,
            "cold_frame_us":self.cold.map(|d| d.as_micros()), "samples":self.steady.len(),
            "frame_us":frame, "input_us":input,
            "skipped_frames":r.skipped_frames, "skipped_duration_us":r.skipped_duration.as_micros(),
            "device_losses":r.device_losses, "cpu_fallbacks":r.cpu_fallbacks,
            "stages":{
                "update_us":metric(|c| c.us(Update)),
                "update_nested":update_nested(&mut metric),
                "layout_us":metric(|c| c.us(Layout)),
                "layout_nested":layout_nested(&mut metric),
                "scene_encode_us":metric(|c| c.us(SceneEncode)),
                "acquire_us":metric(|c| c.us(Acquire)),
                "render_submit_us":metric(|c| c.us(RenderSubmit)),
                "present_return_us":metric(|c| c.us(PresentReturn)),
                "cpu_present_us":metric(|c| c.us(CpuPresent))
            },
            "fragment_commit":fragment_commit(&mut metric),
            "painter_sync":painter_sync(&mut metric),
            "layout_work":layout_work(&mut metric),
            "work":work(metric)
        })
    }

    // Faults belong to the backend that failed, not the successful repaint.
    fn flush(&mut self) {
        if self.summary_mode == Summary::Off {
            return;
        }
        let Some(backend) = self.backend else { return };
        let (losses, fallbacks) = self.profile.take_faults();
        self.reliability.device_losses += losses;
        self.reliability.cpu_fallbacks += fallbacks;
        self.report_batch();
        let summary = self.summary(backend);
        if self.summary_mode == Summary::Json {
            crate::app::telemetry::emit(summary);
        } else {
            eprintln!(
                "Glui perf: {:?} renderer={backend} steady samples={} cold_frame_us={} frame_us={} input_us={} skipped_frames={} skipped_duration_us={} device_losses={} cpu_fallbacks={}",
                self.window,
                self.steady.len(),
                summary["cold_frame_us"],
                summary["frame_us"],
                summary["input_us"],
                summary["skipped_frames"],
                summary["skipped_duration_us"],
                summary["device_losses"],
                summary["cpu_fallbacks"]
            );
            if !self.steady.is_empty() {
                eprintln!(
                    "Glui perf: stages={} work={}",
                    summary["stages"], summary["work"]
                );
            }
        }
        self.steady.clear();
        self.cursor = 0;
        self.cold = None;
        self.reliability = Reliability::default();
    }
}

impl Drop for Metrics {
    fn drop(&mut self) {
        self.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coalesced_input_counts_once_and_includes_queue_time_but_not_idle_frames() {
        let mut m = Metrics::new("main", Summary::Text, false);
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        m.queue_input(start);
        m.queue_input(at(5));
        m.presented("vello-gpu", at(9), at(12));
        m.presented("vello-gpu", at(100), at(102));
        assert_eq!(m.batch[0].input, Some(Duration::from_millis(12)));
        assert_eq!(m.batch[1].input, None);
        assert_eq!(m.batch[0].frame, Duration::from_millis(3));
        assert_eq!(m.batch[1].frame, Duration::from_millis(2));
        m.queue_input(at(103));
        m.presented("cpu", at(104), at(108));
        assert_eq!(m.batch[0].input, Some(Duration::from_millis(5)));
        assert!(m.steady.is_empty());
    }

    #[cfg(feature = "gpu")]
    #[test]
    fn skipped_frames_back_off_and_keep_the_oldest_input_until_presented() {
        use super::super::{PresentStatus::*, Presentation};

        let mut metrics = Metrics::new("main", Summary::Text, false);
        let mut state = Presentation::default();
        let input = Instant::now();
        metrics.queue_input(input);
        let mut now = input;
        let frame = Duration::from_millis(2);
        let mut delay = Duration::ZERO;
        for _ in 0..20 {
            let end = now + frame;
            assert!(!state.finish(SkippedRetry, Some(&mut metrics), "wgpu-gui", now, end));
            let due = state.deadline.unwrap();
            assert!(due > end && due - end >= delay && due - end <= Duration::from_secs(1));
            delay = due - end;
            assert!(!state.retry_due(end));
            assert!(state.retry_due(due));
            assert!(!state.retry_due(due));
            now = due;
            metrics.queue_input(now);
        }
        assert!(metrics.batch.is_empty());
        assert_eq!(metrics.reliability.skipped_frames, 20);
        assert_eq!(metrics.reliability.skipped_duration, frame * 20);
        assert!(state.finish(Presented, Some(&mut metrics), "wgpu-gui", now, now + frame));
        assert_eq!(metrics.batch[0].frame, frame);
        assert_eq!(metrics.batch[0].input, Some(now + frame - input));
        assert!(state.deadline.is_none());
        assert!(!state.finish(SkippedRetry, None, "wgpu-gui", now, now + frame));
        assert!(state.deadline.unwrap() < now + frame + delay);
    }

    #[cfg(feature = "gpu")]
    #[test]
    fn scripted_gpu_faults_only_finish_after_successful_repaint() {
        use super::super::{PresentStatus::*, Presentation};

        for (skips, last, fail) in [
            (12, Presented, false),
            (1, DeviceLost, false),
            (0, DeviceLost, true),
        ] {
            let mut metrics = Metrics::new("main", Summary::Text, false);
            let mut state = Presentation::default();
            let start = Instant::now();
            let mut now = start;
            let mut repaints = 0;
            for i in 0..=skips {
                metrics.queue_input(now);
                let end = now + Duration::from_millis(2);
                let status = if i == skips { last } else { SkippedRetry };
                metrics.backend(true);
                let result = status.or_cpu(&metrics.profile, || {
                    repaints += 1;
                    anyhow::ensure!(!fail, "CPU surface unavailable");
                    Ok(())
                });
                if status == DeviceLost && fail {
                    assert_eq!(result.unwrap_err().to_string(), "CPU surface unavailable");
                    assert!(metrics.batch.is_empty());
                    assert_eq!(metrics.profile.take_faults(), (1, 0));
                    assert_eq!(metrics.pending, Some(start));
                    break;
                }
                let presented = state.finish(
                    result.unwrap(),
                    Some(&mut metrics),
                    if repaints == 0 { "vello-gpu" } else { "cpu" },
                    now,
                    end,
                );
                assert_eq!(presented, i == skips);
                if presented {
                    assert_eq!(metrics.batch[0].input, Some(end - start));
                    assert_eq!(metrics.batch[0].frame, end - now);
                    assert!(state.deadline.is_none());
                } else {
                    now = end + Duration::from_millis(16 << i.min(5));
                    assert!(!state.retry_due(now - Duration::from_nanos(1)));
                    assert!(state.retry_due(now));
                    assert_eq!(metrics.pending, Some(start));
                }
            }
            assert_eq!(repaints, usize::from(last == DeviceLost));
        }
    }

    #[test]
    fn frame_output_is_independent_of_batch_format() {
        assert_eq!(modes(None, None), None);
        assert_eq!(modes(Some("bad"), Some("0")), None);
        assert_eq!(modes(Some("1"), None), Some((Summary::Text, false)));
        assert_eq!(modes(Some("json"), None), Some((Summary::Json, false)));
        assert_eq!(modes(Some("json"), Some("1")), Some((Summary::Json, true)));
        assert_eq!(modes(None, Some("1")), Some((Summary::Off, true)));
        assert_eq!(modes(Some("frames"), None), Some((Summary::Off, true)));
    }

    #[test]
    fn frame_records_identify_the_presenting_backend() {
        let stages = StageCounters::default();
        let record = |name| frame_json("editor", 17, 123456789, name, (800, 600, 1.5), &stages);
        assert_eq!(record("cpu")["backend"], "cpu");
        assert_eq!(record("wgpu-gui")["backend"], "wgpu-gui");
        assert_eq!(
            record("vello-gpu"),
            json!({
                "type": "frame", "window":"editor", "seq": 17, "ts_ns": 123456789, "backend": "vello-gpu",
                "width": 800, "height": 600, "scale": 1.5,
                "update_us": 0, "layout_us": 0, "acquire_us": 0, "scene_encode_us": 0,
                "render_submit_us": 0, "present_return_us": 0, "cpu_present_us": 0,
            })
        );
    }

    #[test]
    fn disabled_environment_creates_no_metrics() {
        // Avoid mutating process-wide environment while other tests run.
        if std::env::var_os("GLUI_PERF").is_some() || std::env::var_os("GLUI_PERF_FRAMES").is_some()
        {
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .env_remove("GLUI_PERF")
                .env_remove("GLUI_PERF_FRAMES")
                .arg("disabled_environment_creates_no_metrics")
                .output()
                .unwrap();
            assert!(output.status.success());
        } else {
            assert!(Metrics::from_env("main").is_none());
        }
    }

    #[test]
    fn nearest_rank_and_wrapped_steady_window_exclude_cold_frame() {
        let mut batch: Vec<_> = (1..=BATCH as u64).rev().collect();
        assert_eq!(
            stats(&mut batch).unwrap(),
            Stats {
                samples: 120,
                p50: 60,
                p95: 114,
                p99: 119,
                max: 120
            }
        );
        let mut m = Metrics::new("main", Summary::Json, false);
        let start = Instant::now();
        m.presented("vello-gpu", start, start + Duration::from_secs(1));
        for us in 1..=2050 {
            m.profile.count(|c| c.rows_reused = us);
            m.presented("vello-gpu", start, start + Duration::from_micros(us));
            if us == 2048 {
                let summary = m.summary("gpu");
                assert_eq!(summary["cold_frame_us"], 1_000_000);
                assert_eq!(
                    summary["frame_us"],
                    json!({"samples":2048,"p50":1024,"p95":1946,"p99":2028,"max":2048})
                );
            }
        }
        let summary = m.summary("gpu");
        assert_eq!(
            summary["frame_us"],
            json!({"samples":2048,"p50":1026,"p95":1948,"p99":2030,"max":2050})
        );
        assert_eq!(
            summary["work"]["rows_reused"],
            json!({"p50":1026,"p95":1948})
        );
    }
}
