use super::{
    AnimationRuntime, Duration, FastMap, FrameProfile, NodeId, PresentationOverride,
    sampling::Sample,
};
use glui_bytecode::TimingSpec;

pub(super) struct FlipTrack {
    start: Duration,
    timing: TimingSpec,
    from: (f32, f32),
    velocity: (f32, f32),
}

impl FlipTrack {
    fn sample(&self, now: Duration) -> Sample {
        Sample::at(self.timing, (now - self.start).as_secs_f64() * 1000.)
    }
}

fn clear(map: &mut FastMap<NodeId, PresentationOverride>, node: NodeId) {
    let entry = map.get_mut(&node).unwrap();
    entry.flip = None;
    if *entry == PresentationOverride::default() {
        map.remove(&node);
    }
}

impl AnimationRuntime {
    pub(crate) fn allows_flip(&self, node: NodeId) -> bool {
        !self.reduced && !self.force_reduced(node)
    }

    pub(crate) fn retain_flips(
        &mut self,
        container: impl Fn(NodeId) -> Option<NodeId>,
        profile: &FrameProfile,
    ) {
        self.flip_tracks.retain(|&node, _| {
            if let Some(parent) = container(node)
                && !self.lifecycle.force_reduced(parent)
                && !self.lifecycle.force_reduced(node)
            {
                return true;
            }
            clear(&mut self.presentation, node);
            self.dirty.entry(node).or_default().geometry = true;
            profile.count(|c| c.animation_tracks_cancelled += 1);
            false
        });
    }

    pub(crate) fn invert_flip(
        &mut self,
        node: NodeId,
        delta: kurbo::Vec2,
        scale: f64,
        timing: TimingSpec,
        profile: &FrameProfile,
    ) {
        let previous = self.flip_tracks.remove(&node);
        if previous.is_some() {
            profile.count(|c| c.animation_tracks_cancelled += 1);
        }
        if delta.hypot() <= 0.5 {
            if previous.is_some() {
                clear(&mut self.presentation, node);
            }
            return;
        }
        let velocity = match previous {
            Some(track)
                if matches!(
                    (track.timing, timing),
                    (TimingSpec::Spring(_), TimingSpec::Spring(_))
                ) =>
            {
                let sample = track.sample(self.now);
                (
                    sample.channel(track.from.0, 0., track.velocity.0).1,
                    sample.channel(track.from.1, 0., track.velocity.1).1,
                )
            }
            _ => (0., 0.),
        };
        let from = ((delta.x / scale) as f32, (delta.y / scale) as f32);
        self.flip_tracks.insert(
            node,
            FlipTrack {
                start: self.now,
                timing,
                from,
                velocity,
            },
        );
        // The full geometry pass that requested inversion projects this first sample.
        self.presentation.entry(node).or_default().flip = Some(from);
        profile.count(|c| {
            c.animation_tracks_started += 1;
            c.animation_tracks_sampled += 1;
        });
    }

    pub(super) fn advance_flips(&mut self, profile: &FrameProfile) {
        self.flip_tracks.retain(|&node, track| {
            self.dirty.entry(node).or_default().geometry = true;
            profile.count(|c| c.animation_tracks_sampled += 1);
            let sample = track.sample(self.now);
            if matches!(sample, Sample::End) {
                clear(&mut self.presentation, node);
                profile.count(|c| c.animation_completed += 1);
                return false;
            }
            self.presentation.get_mut(&node).unwrap().flip = Some((
                sample.channel(track.from.0, 0., track.velocity.0).0,
                sample.channel(track.from.1, 0., track.velocity.1).0,
            ));
            true
        });
    }
}
