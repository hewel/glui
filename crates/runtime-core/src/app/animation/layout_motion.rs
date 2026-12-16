use super::{
    AnimationRuntime, Duration, FastMap, FrameProfile, InvalidationKind, NodeId,
    PresentationOverride, Resolved, sampling::Sample,
};
use glui_bytecode::{RevealAxisSpec, TimingSpec};

pub(super) struct Scalar {
    start: Duration,
    timing: TimingSpec,
    from: f32,
    to: f32,
    velocity: f32,
    current: f32,
}

impl Scalar {
    fn new(now: Duration, timing: TimingSpec, from: f32, to: f32, previous: Option<Self>) -> Self {
        let mut velocity = 0.;
        let mut current = from;
        if let Some(track) = previous {
            current = track.current;
            if matches!(
                (track.timing, timing),
                (TimingSpec::Spring(_), TimingSpec::Spring(_))
            ) {
                velocity = track
                    .sample(now)
                    .channel(track.from, track.to, track.velocity)
                    .1;
            }
        }
        Self {
            start: now,
            timing,
            from: current,
            to,
            velocity,
            current,
        }
    }

    fn sample(&self, now: Duration) -> Sample {
        Sample::at(self.timing, (now - self.start).as_secs_f64() * 1000.)
    }

    fn advance(&mut self, now: Duration, reduced: bool, profile: &FrameProfile) -> bool {
        let sample = if reduced {
            Sample::End
        } else {
            self.sample(now)
        };
        self.current = sample.channel(self.from, self.to, self.velocity).0.max(0.);
        let done = matches!(sample, Sample::End);
        profile.count(|c| {
            c.animation_tracks_sampled += 1;
            if reduced {
                c.animation_tracks_cancelled += 1;
            } else if done {
                c.animation_completed += 1;
            }
        });
        !done
    }
}

fn present(
    map: &mut FastMap<NodeId, PresentationOverride>,
    node: NodeId,
    reveal: Option<(RevealAxisSpec, f32)>,
) {
    if let Some(value) = reveal {
        map.entry(node).or_default().reveal = Some(value);
    } else if let Some(entry) = map.get_mut(&node) {
        entry.reveal = None;
        if *entry == PresentationOverride::default() {
            map.remove(&node);
        }
    }
}

impl AnimationRuntime {
    pub(crate) fn sync_layout_motion(
        &mut self,
        node: NodeId,
        old: Option<&Resolved>,
        style: &Resolved,
        height: f32,
        profile: &FrameProfile,
    ) {
        let reduced = self.reduced || self.force_reduced(node);
        let before = old.and_then(Resolved::reveal);
        let after = style.reveal();
        if before != after || (reduced && self.reveals.contains_key(&node)) {
            let previous = self.reveals.remove(&node);
            if previous.is_some() {
                profile.count(|c| c.animation_tracks_cancelled += 1);
            }
            let mut value = after.and_then(|(open, axis, _)| (!open).then_some((axis, 0.)));
            if let (Some((was_open, _, _)), Some((open, axis, timing))) = (before, after)
                && (was_open != open || previous.is_some())
                && !reduced
                && timing.duration_ms() != 0
            {
                let track = Scalar::new(
                    self.now,
                    timing,
                    f32::from(was_open),
                    f32::from(open),
                    previous.map(|(_, t)| t),
                );
                value = Some((axis, track.current));
                self.reveals.insert(node, (axis, track));
                profile.count(|c| c.animation_tracks_started += 1);
            }
            present(&mut self.presentation, node, value);
            if old.is_some() {
                self.dirty
                    .entry(node)
                    .or_default()
                    .mark(InvalidationKind::Geometry);
            }
        }
        let before = old.and_then(Resolved::collapse);
        let after = style.collapse();
        if before != after || (reduced && self.collapses.contains_key(&node)) {
            let previous = self.collapses.remove(&node);
            if previous.is_some() {
                profile.count(|c| c.animation_tracks_cancelled += 1);
            }
            if let (Some((was_open, _)), Some((open, timing))) = (before, after)
                && (was_open != open || previous.is_some())
                && !reduced
                && timing.duration_ms() != 0
            {
                let track = Scalar::new(self.now, timing, height, 0., previous);
                self.collapses.insert(node, track);
                self.dirty.entry(node).or_default().measure = open;
                profile.count(|c| c.animation_tracks_started += 1);
            }
            self.dirty
                .entry(node)
                .or_default()
                .mark(InvalidationKind::Layout);
        }
    }

    pub(crate) fn collapse_height(&self, node: NodeId, style: &Resolved) -> Option<f32> {
        let (open, _) = style.collapse()?;
        self.collapses
            .get(&node)
            .map(|t| t.current)
            .or_else(|| (!open).then_some(0.))
    }

    pub(crate) fn measure_opening(&mut self, mut measure: impl FnMut(NodeId, f32) -> f32) {
        for (&id, dirty) in &self.dirty {
            if dirty.measure {
                let track = self.collapses.get_mut(&id).unwrap();
                track.to = measure(id, track.current);
            }
        }
    }

    pub(super) fn advance_layout_motion(&mut self, profile: &FrameProfile) {
        self.reveals.retain(|&node, (axis, track)| {
            let active = track.advance(self.now, self.reduced, profile);
            track.current = track.current.min(1.);
            let value = (active || track.to == 0.).then_some((*axis, track.current));
            present(&mut self.presentation, node, value);
            self.dirty
                .entry(node)
                .or_default()
                .mark(InvalidationKind::Geometry);
            active
        });
        self.collapses.retain(|&node, track| {
            self.dirty
                .entry(node)
                .or_default()
                .mark(InvalidationKind::Layout);
            track.advance(self.now, self.reduced, profile)
        });
    }
}
