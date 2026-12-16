use crate::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FrameTime {
    pub elapsed: Duration,
    pub frame_id: u64,
}

#[derive(Clone, Copy)]
pub(crate) struct AnimationClock {
    time_origin: Instant,
    frame_time: Duration,
    frame_id: u64,
    paused_at: Option<Instant>,
    // Virtual time can exceed the host's representable past (notably on web).
    origin_offset: Duration,
    manual: bool,
}

impl AnimationClock {
    pub fn new(origin: Instant) -> Self {
        Self {
            time_origin: origin,
            frame_time: Duration::ZERO,
            frame_id: 0,
            paused_at: None,
            origin_offset: Duration::ZERO,
            manual: false,
        }
    }

    pub fn resolve_frame(&mut self, now: Instant) -> FrameTime {
        if !self.paused() {
            if self.manual {
                self.rebase_clock(now);
            }
            self.frame_time = self
                .origin_offset
                .saturating_add(now.saturating_duration_since(self.time_origin));
        }
        self.frame_id += 1;
        self.resolve_at_frame_time()
    }

    pub fn resolve_at_frame_time(&self) -> FrameTime {
        FrameTime {
            elapsed: self.frame_time,
            frame_id: self.frame_id,
        }
    }

    pub fn rebase_clock(&mut self, now: Instant) {
        (self.time_origin, self.origin_offset) = match now.checked_sub(self.frame_time) {
            Some(origin) => (origin, Duration::ZERO),
            None => (now, self.frame_time),
        };
        self.manual = false;
    }

    pub fn paused(&self) -> bool {
        self.paused_at.is_some()
    }

    pub fn pause(&mut self, now: Instant) {
        if !self.paused() {
            self.paused_at = Some(now);
            if !self.manual {
                // Include the visible interval between the last paint and hiding.
                let elapsed = now.saturating_duration_since(self.time_origin);
                self.frame_time = self
                    .frame_time
                    .max(self.origin_offset.saturating_add(elapsed));
            }
        }
    }

    pub fn resume(&mut self, now: Instant) {
        if self.paused_at.take().is_some() && !self.manual {
            self.rebase_clock(now);
        }
    }

    pub fn tick(&mut self, delta: Duration) -> FrameTime {
        if !self.paused() {
            self.manual = true;
            self.frame_time = self.frame_time.saturating_add(delta);
        }
        self.frame_id += 1;
        self.resolve_at_frame_time()
    }

    pub fn deadline_to_instant(&self, at: Duration, now: Instant) -> Instant {
        now + at.saturating_sub(self.frame_time)
    }

    // Polling must not restart the remaining delay on every event-loop turn.
    pub fn deadline(&self, at: Duration, now: Instant) -> Instant {
        let anchor = if self.manual {
            now
        } else {
            self.time_origin + (self.frame_time - self.origin_offset)
        };
        self.deadline_to_instant(at, anchor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn freeze_pause_and_rebase_preserve_logical_deadlines() {
        let start = Instant::now();
        let mut clock = AnimationClock::new(start);
        let step = Duration::from_millis(20);
        let now = start + step;
        let frame = clock.resolve_frame(now);
        assert_eq!(frame.elapsed, step);
        for _ in 0..3 {
            assert_eq!(clock.resolve_at_frame_time(), frame);
        }
        assert_eq!(clock.deadline_to_instant(step * 2, now), now + step);
        clock.pause(now);
        let later = now + Duration::from_secs(60);
        assert_eq!(clock.resolve_frame(later).elapsed, step);
        clock.resume(later);
        assert_eq!(clock.resolve_frame(later).elapsed, step);
        assert_eq!(clock.deadline_to_instant(step * 2, later), later + step);
        clock.rebase_clock(later + step);
        assert_eq!(
            clock.deadline_to_instant(Duration::ZERO, later + step),
            later + step
        );
        assert_eq!(clock.resolve_frame(later + step * 2).elapsed, step * 2);
    }

    #[test]
    fn virtual_ticks_are_exact_even_at_zero() {
        let mut clock = AnimationClock::new(Instant::now());
        assert_eq!(clock.tick(Duration::ZERO).elapsed, Duration::ZERO);
        let step = Duration::from_millis(50);
        let frame = clock.tick(step);
        assert_eq!(frame.elapsed, step);
        let next = clock.tick(Duration::ZERO);
        assert_eq!(next.elapsed, step);
        assert_eq!(next.frame_id, frame.frame_id + 1);
    }
}
