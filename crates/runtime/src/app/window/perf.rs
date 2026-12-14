//! Opt-in, per-window timings. The endpoint is the native renderer returning,
//! not compositor scanout. Keep only the oldest pending input in each frame.
use std::time::{Duration, Instant};

use winit::{event::WindowEvent, window::WindowId};

const BATCH: usize = 120;

pub(super) struct Metrics {
    window: WindowId,
    backend: Option<&'static str>,
    pending: Option<Instant>,
    frames: Vec<Duration>,
    inputs: Vec<Duration>,
}

impl Metrics {
    pub(super) fn from_env(window: WindowId) -> Option<Self> {
        (std::env::var("GLUI_PERF").as_deref() == Ok("1")).then(|| Self::new(window))
    }

    fn new(window: WindowId) -> Self {
        Self {
            window,
            backend: None,
            pending: None,
            frames: Vec::with_capacity(BATCH),
            inputs: Vec::with_capacity(BATCH),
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

    pub(super) fn presented(&mut self, gpu: bool, started: Instant, finished: Instant) {
        let backend = if gpu { "gpu" } else { "cpu" };
        if self.backend != Some(backend) {
            self.report();
            self.backend = Some(backend);
            eprintln!("Glui perf: {:?} renderer={backend}", self.window);
        }
        self.frames.push(finished - started);
        if let Some(received) = self.pending.take() {
            self.inputs.push(finished - received);
        }
        if self.frames.len() == BATCH {
            self.report();
        }
    }

    fn report(&mut self) {
        if self.frames.is_empty() {
            return;
        }
        let (median, p95) = percentiles(&mut self.frames);
        let backend = self.backend.unwrap();
        eprint!(
            "Glui perf: {:?} renderer={backend} frames={} frame_ms p50={median:.2} p95={p95:.2}",
            self.window,
            self.frames.len(),
        );
        if self.inputs.is_empty() {
            eprintln!(" input_frames=0");
        } else {
            let (median, p95) = percentiles(&mut self.inputs);
            eprintln!(
                " input_frames={} input_ms p50={median:.2} p95={p95:.2}",
                self.inputs.len(),
            );
        }
        self.frames.clear();
        self.inputs.clear();
    }
}

impl Drop for Metrics {
    fn drop(&mut self) {
        self.report();
    }
}

fn percentiles(samples: &mut [Duration]) -> (f64, f64) {
    samples.sort_unstable();
    let ms = |p: usize| samples[(samples.len() * p).div_ceil(100) - 1].as_secs_f64() * 1000.0;
    (ms(50), ms(95))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coalesced_input_counts_once_and_includes_queue_time_but_not_idle_frames() {
        let mut m = Metrics::new(WindowId::from_raw(1));
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        m.queue_input(start);
        m.queue_input(at(5));
        m.presented(true, at(9), at(12));
        m.presented(true, at(100), at(102));
        assert_eq!(m.inputs, [Duration::from_millis(12)]);
        assert_eq!(
            m.frames,
            [Duration::from_millis(3), Duration::from_millis(2)]
        );
        m.queue_input(at(103));
        m.presented(false, at(104), at(108));
        assert_eq!(m.inputs, [Duration::from_millis(5)]);
    }

    #[cfg(feature = "gpu")]
    #[test]
    fn skipped_frames_back_off_and_keep_the_oldest_input_until_presented() {
        use super::super::{PresentStatus::*, Presentation};

        let mut metrics = Metrics::new(WindowId::from_raw(1));
        let mut state = Presentation::default();
        let input = Instant::now();
        metrics.queue_input(input);
        let mut now = input;
        let frame = Duration::from_millis(2);
        let mut delay = Duration::ZERO;
        for _ in 0..20 {
            let end = now + frame;
            assert!(!state.finish(SkippedRetry, Some(&mut metrics), true, now, end));
            let due = state.deadline.unwrap();
            assert!(due > end && due - end >= delay && due - end <= Duration::from_secs(1));
            delay = due - end;
            assert!(!state.retry_due(end));
            assert!(state.retry_due(due));
            assert!(!state.retry_due(due));
            now = due;
            metrics.queue_input(now);
        }
        assert!(metrics.frames.is_empty() && metrics.inputs.is_empty());
        assert!(state.finish(Presented, Some(&mut metrics), true, now, now + frame));
        assert_eq!(metrics.frames, [frame]);
        assert_eq!(metrics.inputs, [now + frame - input]);
        assert!(state.deadline.is_none());
        assert!(!state.finish(SkippedRetry, None, true, now, now + frame));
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
            let mut metrics = Metrics::new(WindowId::from_raw(1));
            let mut state = Presentation::default();
            let start = Instant::now();
            let mut now = start;
            let mut repaints = 0;
            for i in 0..=skips {
                metrics.queue_input(now);
                let end = now + Duration::from_millis(2);
                let status = if i == skips { last } else { SkippedRetry };
                let result = status.or_cpu(|| {
                    repaints += 1;
                    anyhow::ensure!(!fail, "CPU surface unavailable");
                    Ok(())
                });
                if status == DeviceLost && fail {
                    assert_eq!(result.unwrap_err().to_string(), "CPU surface unavailable");
                    assert!(metrics.frames.is_empty() && metrics.inputs.is_empty());
                    assert_eq!(metrics.pending, Some(start));
                    break;
                }
                let presented =
                    state.finish(result.unwrap(), Some(&mut metrics), repaints == 0, now, end);
                assert_eq!(presented, i == skips);
                if presented {
                    assert_eq!(metrics.inputs, [end - start]);
                    assert_eq!(metrics.frames, [end - now]);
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
    fn nearest_rank_p95_excludes_the_slowest_of_twenty_frames() {
        let mut frames: Vec<_> = (1..=20).rev().map(Duration::from_millis).collect();
        assert_eq!(percentiles(&mut frames), (10.0, 19.0));
        assert_eq!(percentiles(&mut frames[..1]), (1.0, 1.0));
    }
}
