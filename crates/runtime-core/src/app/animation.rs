mod clips;
mod clock;
mod flip;
mod layout_motion;
use clips::ActiveClip;
mod lifecycle;
pub(crate) use lifecycle::LifecycleCompletion;
mod presentation;
mod sampling;
mod tracks;

use super::{FastMap, FrameProfile, NodeId, Scene, style::Resolved};
use presentation::PresentationOverride;
pub(crate) use presentation::Presented;
use tracks::{ActiveTrack, InvalidationKind, PROPERTIES, TrackKey};

use super::{App, AppBackend};
use crate::{Duration, Instant};
use anyhow::Result;
pub(crate) use clock::AnimationClock;
pub(crate) use clock::FrameTime;

pub const MAX_SETTLE_PASSES: usize = 3;

#[derive(Default)]
pub(crate) struct Dirty {
    pub paint: bool,
    pub geometry: bool,
    pub layout: bool,
    pub measure: bool,
}

#[derive(Default)]
pub(crate) struct AnimationRuntime {
    now: Duration,
    reduced: bool,
    tracks: FastMap<TrackKey, ActiveTrack>,
    flip_tracks: FastMap<NodeId, flip::FlipTrack>,
    reveals: FastMap<NodeId, (glui_bytecode::RevealAxisSpec, layout_motion::Scalar)>,
    collapses: FastMap<NodeId, layout_motion::Scalar>,
    clips: FastMap<NodeId, ActiveClip>,
    presentation: FastMap<NodeId, PresentationOverride>,
    channels: ChannelCounts,
    pub dirty: FastMap<NodeId, Dirty>,
    lifecycle: lifecycle::Lifecycles,
}

fn mark(dirty: &mut FastMap<NodeId, Dirty>, key: TrackKey) {
    dirty.entry(key.node).or_default().mark(key.invalidation());
}

impl Dirty {
    fn mark(&mut self, kind: InvalidationKind) {
        match kind {
            InvalidationKind::Paint => self.paint = true,
            InvalidationKind::Geometry => self.geometry = true,
            InvalidationKind::Layout => self.layout = true,
        }
    }
}

// Count samples, not nodes: a clip and a transition can coexist on one node.
// Ink includes held exit values, while paint and transform count only motion.
#[derive(Default)]
struct ChannelCounts {
    ink: usize,
    transform: usize,
    paint: usize,
}

impl ChannelCounts {
    fn add(&mut self, sample: &PresentationOverride) {
        self.ink += sample.ink.is_some() as usize;
        self.transform += sample.transforms() as usize;
        self.paint += sample.paints() as usize;
    }

    fn remove(&mut self, sample: &PresentationOverride) {
        self.ink -= sample.ink.is_some() as usize;
        self.transform -= sample.transforms() as usize;
        self.paint -= sample.paints() as usize;
    }

    fn present(
        &mut self,
        track: &ActiveTrack,
        now: Duration,
        property: glui_bytecode::MotionProperty,
        sample: &mut PresentationOverride,
    ) {
        self.remove(sample);
        track.present(now, property, sample);
        self.add(sample);
    }
}

fn remove_override(
    map: &mut FastMap<NodeId, PresentationOverride>,
    channels: &mut ChannelCounts,
    key: TrackKey,
) {
    let entry = map.get_mut(&key.node).unwrap();
    channels.remove(entry);
    entry.clear(key.property);
    channels.add(entry);
    if *entry == PresentationOverride::default() {
        map.remove(&key.node);
    }
}

impl AnimationRuntime {
    pub fn presented<'a>(&'a self, node: NodeId, style: &'a Resolved) -> Presented<'a> {
        if !self.has_presentation() {
            return Presented {
                style,
                overrides: None,
                clip: None,
            };
        }
        Presented {
            style,
            overrides: self.overrides(node),
            clip: self.clip_sample(node),
        }
    }

    fn overrides(&self, node: NodeId) -> Option<&PresentationOverride> {
        (!self.presentation.is_empty())
            .then(|| self.presentation.get(&node))
            .flatten()
    }

    fn clip_sample(&self, node: NodeId) -> Option<&PresentationOverride> {
        (!self.clips.is_empty())
            .then(|| self.clips.get(&node))
            .flatten()
            .map(|clip| &clip.sample)
    }

    pub fn has_active_transform(&self) -> bool {
        self.channels.transform != 0 || !self.flip_tracks.is_empty()
    }

    pub fn has_active_ink(&self) -> bool {
        self.channels.ink != 0
    }

    pub fn is_paint_animating(&self, node: NodeId) -> bool {
        self.channels.paint != 0
            && (self
                .overrides(node)
                .is_some_and(PresentationOverride::paints)
                || self
                    .clip_sample(node)
                    .is_some_and(PresentationOverride::paints))
    }

    pub fn local_motion(&self, node: NodeId) -> super::paint::list::MotionHint {
        use super::paint::list::MotionHint::Static;
        self.overrides(node)
            .map_or(Static, PresentationOverride::motion)
            .max(
                self.clip_sample(node)
                    .map_or(Static, PresentationOverride::motion),
            )
    }

    pub fn has_presentation(&self) -> bool {
        !self.presentation.is_empty() || !self.clips.is_empty()
    }

    pub fn needs_layout(&self) -> bool {
        !self.dirty.is_empty() && self.dirty.values().any(|dirty| dirty.layout)
    }

    pub fn is_animating(&self) -> bool {
        self.lifecycle.deferred
            || !self.reveals.is_empty()
            || !self.collapses.is_empty()
            || !self.flip_tracks.is_empty()
            || !self.clips.is_empty()
            || self.tracks.values().any(|track| self.now >= track.start_at)
    }

    pub fn has_finite_motion(&self) -> bool {
        self.lifecycle.deferred
            || !self.reveals.is_empty()
            || !self.collapses.is_empty()
            || !self.flip_tracks.is_empty()
            || !self.tracks.is_empty()
            || self.clips.values().any(|clip| !clip.looping)
    }

    pub fn next_deadline(&self) -> Option<Duration> {
        self.tracks
            .values()
            .map(|t| t.start_at)
            .filter(|at| *at > self.now)
            .min()
    }

    pub fn set_reduced(&mut self, reduced: bool, profile: &FrameProfile) {
        self.reduced = reduced;
        if reduced {
            self.retain_flips(|_| None, profile);
            self.advance_layout_motion(profile);
            profile.count(|c| c.animation_tracks_cancelled += self.tracks.len() as u64);
            for (key, track) in self.tracks.drain() {
                mark(&mut self.dirty, key);
                if track.exit.is_some() {
                    self.channels.present(
                        &track,
                        track.end_at,
                        key.property,
                        self.presentation.get_mut(&key.node).unwrap(),
                    );
                } else {
                    remove_override(&mut self.presentation, &mut self.channels, key);
                }
            }
            for (node, clip) in self.clips.drain() {
                self.channels.remove(&clip.sample);
                clip.invalidate(node, &mut self.dirty);
                profile.count(|c| c.animation_tracks_cancelled += 1);
            }
            self.lifecycle.snap(self.now);
        }
    }

    pub fn retain_scene(&mut self, scene: &Scene, profile: &FrameProfile) {
        self.tracks.retain(|key, _| {
            let live = scene.index.contains_key(&key.node);
            if !live {
                profile.count(|c| c.animation_tracks_cancelled += 1);
            }
            live
        });
        self.clips.retain(|node, clip| {
            let live = scene.index.contains_key(node);
            if !live {
                self.channels.remove(&clip.sample);
                profile.count(|c| c.animation_tracks_cancelled += 1);
            }
            live
        });
        self.flip_tracks.retain(|node, _| {
            let live = scene.index.contains_key(node);
            if !live {
                profile.count(|c| c.animation_tracks_cancelled += 1);
            }
            live
        });
        let count = self.reveals.len() + self.collapses.len();
        self.reveals.retain(|id, _| scene.index.contains_key(id));
        self.collapses.retain(|id, _| scene.index.contains_key(id));
        profile.count(|c| {
            c.animation_tracks_cancelled +=
                (count - self.reveals.len() - self.collapses.len()) as u64
        });
        self.lifecycle.retain_scene(scene);
        self.presentation.retain(|node, sample| {
            let live = scene.index.contains_key(node);
            if !live {
                self.channels.remove(sample);
            }
            live
        });
        self.dirty.retain(|node, _| scene.index.contains_key(node));
    }

    pub fn mount(&mut self, node: NodeId, style: &Resolved, profile: &FrameProfile) {
        let Some(motion) = &style.motion else { return };
        if self.reduced || self.force_reduced(node) {
            return;
        }
        self.attach_clip(node, style, profile);
        if self
            .lifecycle
            .members
            .get(&node)
            .is_some_and(|scope| scope.leaving || scope.generation == 0)
        {
            return;
        }
        for property in PROPERTIES {
            let Some((from, timing)) = motion.enter_from[property.index()] else {
                continue;
            };
            if timing.duration_ms() == 0 {
                continue;
            }
            let track = ActiveTrack::enter(property, style, from, timing, self.now);
            self.channels.present(
                &track,
                self.now,
                property,
                self.presentation.entry(node).or_default(),
            );
            self.tracks.insert(TrackKey { node, property }, track);
            profile.count(|c| {
                c.animation_tracks_started += 1;
                c.animation_tracks_sampled += 1;
            });
        }
    }

    pub fn reconcile(
        &mut self,
        node: NodeId,
        old: &Resolved,
        new: &Resolved,
        profile: &FrameProfile,
    ) {
        if (old.motion.is_none() && new.motion.is_none())
            || self.reduced
            || self.force_reduced(node)
        {
            return;
        }
        let before = old.motion.as_ref().and_then(|m| m.animation.as_ref());
        let after = new.motion.as_ref().and_then(|m| m.animation.as_ref());
        if before != after {
            if let Some(clip) = self.clips.remove(&node) {
                self.channels.remove(&clip.sample);
                clip.invalidate(node, &mut self.dirty);
                profile.count(|c| c.animation_tracks_cancelled += 1);
            }
            self.attach_clip(node, new, profile);
        } else if after.is_some()
            && (old.rtl != new.rtl || old.palette != new.palette)
            && let Some(clip) = self.clips.get_mut(&node)
        {
            clip.invalidate(node, &mut self.dirty);
            self.channels.remove(&clip.sample);
            clip.resolve(new, self.now);
            self.channels.add(&clip.sample);
            clip.invalidate(node, &mut self.dirty);
        }
        self.mask_clip(node);
        for property in PROPERTIES {
            let key = TrackKey { node, property };
            if self.lifecycle.exits.contains_key(&key) {
                continue;
            }
            let timing = new
                .timing(property)
                .filter(|&t| t.duration_ms() != 0 || new.delay_ms(property) != 0);
            if (timing.is_some() || self.tracks.get(&key).is_some_and(|t| t.entering))
                && !key.changed(old, new)
            {
                continue;
            }
            let previous = self.tracks.remove(&key);
            if previous.is_some() {
                profile.count(|c| c.animation_tracks_cancelled += 1);
            }
            let Some(timing) = timing else {
                if previous.is_some() {
                    remove_override(&mut self.presentation, &mut self.channels, key);
                    mark(&mut self.dirty, key);
                }
                continue;
            };
            let track = ActiveTrack::new(property, old, new, timing, self.now, previous);
            self.channels.present(
                &track,
                self.now,
                property,
                self.presentation.entry(node).or_default(),
            );
            profile.count(|c| {
                c.animation_tracks_started += 1;
                if track.start_at > self.now {
                    c.animation_pending += 1;
                } else {
                    c.animation_tracks_sampled += 1;
                }
            });
            self.tracks.insert(key, track);
        }
    }

    pub fn advance(&mut self, time: FrameTime, profile: &FrameProfile) {
        if self.now == time.elapsed {
            return;
        }
        self.now = time.elapsed;
        self.advance_flips(profile);
        self.advance_layout_motion(profile);
        self.clips.retain(|&node, clip| {
            self.channels.remove(&clip.sample);
            clip.invalidate(node, &mut self.dirty);
            profile.count(|c| c.animation_tracks_sampled += 1);
            if !clip.advance(self.now) {
                profile.count(|c| c.animation_completed += 1);
                return false;
            }
            if !self.lifecycle.exits.is_empty() {
                self.lifecycle.mask_exit_channels(node, clip);
            }
            self.channels.add(&clip.sample);
            true
        });
        self.tracks.retain(|&key, track| {
            if self.now < track.start_at {
                profile.count(|c| c.animation_pending += 1);
                return true;
            }
            mark(&mut self.dirty, key);
            profile.count(|c| c.animation_tracks_sampled += 1);
            if self.now >= track.end_at {
                if let Some(ticket) = track.exit {
                    self.channels.present(
                        track,
                        track.end_at,
                        key.property,
                        self.presentation.get_mut(&key.node).unwrap(),
                    );
                    self.lifecycle.completed(ticket, track.end_at);
                } else {
                    // Removing the sample exposes the exact target, including None.
                    remove_override(&mut self.presentation, &mut self.channels, key);
                }
                profile.count(|c| c.animation_completed += 1);
                return false;
            }
            self.channels.present(
                track,
                self.now,
                key.property,
                self.presentation.get_mut(&key.node).unwrap(),
            );
            true
        });
    }
}

impl<B: AppBackend> App<B> {
    pub fn is_animating(&self) -> bool {
        !self.tools.paused() && self.painter.animations.is_animating()
    }

    pub fn has_finite_motion(&self) -> bool {
        !self.tools.paused() && !self.clock.paused() && self.painter.animations.has_finite_motion()
    }

    pub fn has_pending_animation(&self) -> bool {
        !self.clock.paused() && self.painter.animations.next_deadline().is_some()
    }

    pub fn clock_paused(&self) -> bool {
        self.clock.paused()
    }

    pub fn animation_deadline(&self, now: Instant) -> Option<Instant> {
        if self.clock.paused() || self.animation_wake_pending {
            return None;
        }
        self.painter
            .animations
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
        for pass in 0..MAX_SETTLE_PASSES {
            self.painter.advance(time);
            resolve(self)?;
            let completions = self.painter.animations.finish(&self.scene);
            if !completions.is_empty() || self.is_animating() {
                self.painter
                    .profile()
                    .count(|c| c.animation_settle_passes += 1);
            }
            if completions.is_empty() {
                break;
            }
            if pass + 1 == MAX_SETTLE_PASSES {
                self.painter.animations.lifecycle.deferred = true;
                break;
            }
            for completion in completions {
                self.painter.animations.lifecycle.deliver(completion.ticket);
                self.dispatch_lifecycle_completion(completion)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glui_bytecode::{EasingSpec::*, MotionProperty::*, StyleRule, StyleValue, TimingSpec::*};
    use peniko::Color;

    #[test]
    fn easing_spring_and_exact_deadlines() {
        use sampling::Sample;
        for (ease, expected) in [
            (Linear, 0.25),
            (EaseIn, 0.015625),
            (EaseOut, 0.578125),
            (EaseInOut, 0.15625),
            (
                CubicBezier(glui_bytecode::BezierSpec::new(0., 0., 1., 1.).unwrap()),
                0.25,
            ),
        ] {
            assert_eq!(
                Sample::at(Tween(100, ease), 25.).channel(0., 1., 0.).0,
                expected
            );
        }
        for ms in [0, 150] {
            assert_eq!(
                Sample::at(Spring(ms), ms.into()).channel(14., 3., 7.),
                (3., 0.)
            );
        }
    }

    fn translated(x: i64, timing: glui_bytecode::TimingSpec) -> Resolved {
        let mut style = glui_bytecode::Style::default();
        let rule = StyleRule::default();
        style.property(rule, "translate", [x, 0, 0, 0]).unwrap();
        style.push(rule, StyleValue::Transition(Translate, timing));
        crate::app::Style::from(style).resolve(None, 0, 320., false)
    }

    #[test]
    fn retarget_preserves_displayed_position_and_only_spring_velocity() {
        for timing in [Tween(200, Linear), Spring(200)] {
            let a = translated(0, timing);
            let b = translated(100, timing);
            let mut runtime = AnimationRuntime::default();
            let profile = FrameProfile::enabled();
            runtime.reconcile(1, &a, &b, &profile);
            let at = |us| FrameTime {
                elapsed: Duration::from_micros(us),
                frame_id: us,
            };
            let x = |r: &AnimationRuntime| r.presented(1, &a).translate().0;
            runtime.advance(at(99_990), &profile);
            let before = x(&runtime);
            runtime.advance(at(100_000), &profile);
            let mid = x(&runtime);
            runtime.reconcile(1, &b, &a, &profile);
            assert_eq!(x(&runtime), mid);
            runtime.advance(at(100_010), &profile);
            if matches!(timing, Spring(_)) {
                let incoming = (mid - before) / 0.01;
                let outgoing = (x(&runtime) - mid) / 0.01;
                assert!(incoming > 0.2 && (incoming - outgoing).abs() < 0.005);
            } else {
                assert_eq!(mid, 50.);
                runtime.advance(at(200_000), &profile);
                assert_eq!(x(&runtime), 25.);
            }
            runtime.advance(at(300_000), &profile);
            assert_eq!(x(&runtime), 0.);
            assert!(!runtime.has_presentation() && !runtime.is_animating());
        }
    }

    #[test]
    fn transparent_fades_and_border_sides_keep_their_hue() {
        let mut target = translated(0, Tween(100, Linear));
        let motion = target.motion.as_mut().unwrap();
        for property in [Background, BorderColor, InnerBorderColor] {
            motion.timings[property.index()] = Some(Tween(100, Linear));
        }
        let red = Color::new([1., 0., 0., 0.75]);
        target.bg = Some(red);
        target.border_colors = [Some(red), None, Some(Color::WHITE), None];
        target.inner_border = Some(Box::new(crate::app::style::InnerBorder {
            widths: [1.; 4],
            colors: [Some(Color::WHITE); 4],
        }));
        let mut start = target.clone();
        start.bg = None;
        start.inner_border.as_mut().unwrap().colors = [Some(Color::BLACK); 4];
        start.border_colors = [None; 4];
        let mut runtime = AnimationRuntime::default();
        let profile = FrameProfile::enabled();
        runtime.reconcile(1, &start, &target, &profile);
        assert_eq!(runtime.presented(1, &target).bg(), Some(red.with_alpha(0.)));
        runtime.advance(
            FrameTime {
                elapsed: Duration::from_millis(50),
                frame_id: 1,
            },
            &profile,
        );
        let mid = runtime.presented(1, &target);
        assert_eq!(mid.bg(), Some(red.with_alpha(0.375)));
        assert_eq!(
            mid.inner_border_colors(),
            [Some(Color::new([0.5, 0.5, 0.5, 1.])); 4]
        );
        assert_eq!(
            mid.border_colors(),
            [mid.bg(), None, Some(Color::WHITE.with_alpha(0.5)), None]
        );
        runtime.advance(
            FrameTime {
                elapsed: Duration::from_millis(100),
                frame_id: 2,
            },
            &profile,
        );
        assert_eq!(runtime.presented(1, &target).bg(), Some(red));
        assert!(!runtime.has_presentation());
    }

    #[test]
    fn unchanged_target_does_not_restart_and_removing_timing_snaps() {
        let mut runtime = AnimationRuntime::default();
        let profile = FrameProfile::enabled();
        let a = translated(0, Spring(100));
        let mut b = translated(80, Spring(100));
        runtime.reconcile(1, &a, &b, &profile);
        let old = b.clone();
        b.bg = Some(Color::BLACK);
        runtime.reconcile(1, &old, &b, &profile);
        assert_eq!(profile.take().animation_tracks_started, 1);
        b.motion = None;
        runtime.reconcile(1, &old, &b, &profile);
        assert_eq!(runtime.presented(1, &b).translate(), (80., 0.));
        assert!(!runtime.is_animating());
        runtime.reconcile(1, &b, &translated(15, Spring(0)), &profile);
        assert!(!runtime.has_presentation());
    }
}
