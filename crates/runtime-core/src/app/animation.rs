mod clock;

use super::{App, AppBackend};
use crate::{Duration, Instant};
use anyhow::Result;
pub(crate) use clock::AnimationClock;
use clock::FrameTime;

pub const MAX_SETTLE_PASSES: usize = 3;

pub(crate) trait AnimationDriver {
    fn advance(&mut self, time: FrameTime);
    fn finish(&mut self, time: FrameTime) -> bool;
    fn is_animating(&self) -> bool;
    fn next_deadline(&self) -> Option<Duration>;
    fn clear(&mut self);
}

#[derive(Default)]
pub(crate) struct AnimationRuntime {
    #[cfg(test)]
    pub active: bool,
    #[cfg(test)]
    pub pending: Option<Duration>,
    #[cfg(test)]
    pub completions: usize,
    #[cfg(test)]
    sample: Option<FrameTime>,
}

impl AnimationDriver for AnimationRuntime {
    fn advance(&mut self, _time: FrameTime) {
        #[cfg(test)]
        {
            self.sample = Some(_time);
            self.pending.take_if(|at| *at <= _time.elapsed);
        }
    }

    fn finish(&mut self, _time: FrameTime) -> bool {
        #[cfg(test)]
        {
            assert_eq!(self.sample.take(), Some(_time));
            if self.completions > 0 {
                self.completions -= 1;
                return true;
            }
        }
        false
    }

    fn is_animating(&self) -> bool {
        #[cfg(test)]
        {
            self.active
        }
        #[cfg(not(test))]
        {
            false
        }
    }

    fn next_deadline(&self) -> Option<Duration> {
        #[cfg(test)]
        {
            self.pending
        }
        #[cfg(not(test))]
        {
            None
        }
    }

    fn clear(&mut self) {
        *self = Self::default();
    }
}

impl<B: AppBackend> App<B> {
    pub fn is_animating(&self) -> bool {
        !self.tools.paused() && self.animations.is_animating()
    }

    pub fn has_pending_animation(&self) -> bool {
        !self.clock.paused() && self.animations.next_deadline().is_some()
    }

    pub fn clock_paused(&self) -> bool {
        self.clock.paused()
    }

    pub fn animation_deadline(&self, now: Instant) -> Option<Instant> {
        if self.clock.paused() || self.animation_wake_pending {
            return None;
        }
        self.animations
            .next_deadline()
            .map(|at| self.clock.deadline(at, now))
    }

    /// Claim a due wake once, until a frame can consume it.
    pub fn wake_animation(&mut self, now: Instant) -> bool {
        if self.animation_deadline(now).is_some_and(|at| at <= now) {
            self.animation_wake_pending = true;
            self.painter
                .profile()
                .count(|c| c.animation_deadline_wakes += 1);
            return true;
        }
        false
    }

    pub fn pause_clock(&mut self, now: Instant) {
        self.host_paused = true;
        self.sync_clock(now);
    }

    pub fn resume_clock(&mut self, now: Instant) {
        self.host_paused = false;
        self.sync_clock(now);
    }

    pub(super) fn sync_clock(&mut self, now: Instant) {
        if self.host_paused || self.tools.paused() {
            self.clock.pause(now);
        } else {
            self.clock.resume(now);
        }
    }

    pub fn rebase_clock(&mut self, now: Instant) {
        self.clock.rebase_clock(now);
    }

    pub fn begin_frame(&mut self, now: Instant, deliver: bool) -> Result<()> {
        let time = self.clock.resolve_frame(now);
        if deliver && !self.clock.paused() && self.wants_frame() {
            self.frame(time.elapsed)?;
        }
        Ok(())
    }

    pub fn tick_clock(&mut self, delta: Duration) -> Result<()> {
        let time = self.clock.tick(delta);
        if !self.clock.paused() && self.wants_frame() {
            self.frame(time.elapsed)?;
        }
        Ok(())
    }

    /// Completion handlers may invalidate the scene. Repeat resolution, never
    /// the Gleam subscription or the clock step, at the same frozen sample.
    pub fn settle_frame(&mut self, mut resolve: impl FnMut(&mut Self) -> Result<()>) -> Result<()> {
        if self.clock.paused() {
            return resolve(self);
        }
        self.animation_wake_pending = false;
        let time = self.clock.resolve_at_frame_time();
        for _ in 0..MAX_SETTLE_PASSES {
            self.animations.advance(time);
            let result = resolve(self);
            let completed = self.animations.finish(time);
            if completed || self.is_animating() {
                self.painter
                    .profile()
                    .count(|c| c.animation_settle_passes += 1);
            }
            result?;
            if !completed {
                break;
            }
        }
        Ok(())
    }
}

#[test]
fn completion_settling_is_bounded_and_reuses_one_frame() -> Result<()> {
    let effects = super::Effects::with_backend(crate::session::Portable::default());
    let mut app = App::new(
        super::input::editor_package(),
        None,
        1,
        effects,
        "main",
        None,
    )?;
    app.tick_clock(Duration::from_millis(50))?;
    let frame = app.clock.resolve_at_frame_time();
    app.animations.completions = MAX_SETTLE_PASSES + 1;
    let mut passes = 0;
    app.settle_frame(|app| {
        assert_eq!(app.clock.resolve_at_frame_time(), frame);
        passes += 1;
        Ok(())
    })?;
    assert_eq!(passes, MAX_SETTLE_PASSES);
    app.settle_frame(|_| {
        passes += 1;
        Ok(())
    })?;
    assert_eq!(passes, MAX_SETTLE_PASSES + 2);
    Ok(())
}
