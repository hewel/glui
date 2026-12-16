use super::{
    AnimationRuntime, Dirty, Duration, FastMap, FrameProfile, NodeId, PresentationOverride,
    Resolved, TrackKey, mark, sampling::Sample, tracks::Segment,
};
use crate::app::style::ResolvedKeyValue;
use glui_bytecode::{MotionProperty, PlaybackSpec, TimingSpec};

// Sparse per-property timelines: a gap before the next stop holds the previous
// endpoint. Seeking across missed frames and whole loop cycles needs no replay.
struct Stop {
    start: u32,
    timing: TimingSpec,
    to: [f32; 4],
}

struct Channel {
    property: MotionProperty,
    initial: [f32; 4],
    sides: Option<Box<[[f32; 4]; 3]>>,
    stops: Vec<Stop>,
}

impl Channel {
    fn present(&self, ms: f64, out: &mut PresentationOverride) {
        let i = self
            .stops
            .partition_point(|s| f64::from(s.start + s.timing.duration_ms()) <= ms);
        let previous = i.checked_sub(1).map(|j| self.stops[j].to);
        let next = self.stops.get(i);
        let sample = next.map_or(Sample::Start, |s| {
            Sample::at(s.timing, ms - f64::from(s.start))
        });
        let segment = |initial| {
            let from = previous.unwrap_or(initial);
            Segment {
                from,
                to: next.map_or(from, |s| s.to),
                ..Default::default()
            }
        };
        let sides = self.sides.as_deref().map(|s| s.map(segment));
        segment(self.initial).write(sides.as_ref(), sample, self.property, out);
    }
}

pub(super) struct ActiveClip {
    started: Duration,
    duration: u32,
    pub looping: bool,
    channels: Vec<Channel>,
    pub sample: PresentationOverride,
}

impl ActiveClip {
    pub fn resolve(&mut self, style: &Resolved, now: Duration) {
        let (spec, _) = style.motion.as_ref().unwrap().animation.as_ref().unwrap();
        self.sample = PresentationOverride::default();
        self.channels.clear();
        let mut indices = [None; MotionProperty::COUNT];
        let mut add = |v: &glui_bytecode::KeyValueSpec, step: Option<(u32, TimingSpec)>| {
            let Some(value) = ResolvedKeyValue::resolve(v, style) else {
                return;
            };
            let property = v.property();
            let to = value.channels();
            let i = *indices[property.index()].get_or_insert_with(|| {
                let initial = |side| {
                    if step.is_none() {
                        to
                    } else {
                        Segment::target(style, property, side)
                    }
                };
                self.channels.push(Channel {
                    property,
                    initial: initial(0),
                    sides: matches!(
                        property,
                        MotionProperty::BorderColor | MotionProperty::InnerBorderColor
                    )
                    .then(|| Box::new(std::array::from_fn(|i| initial(i + 1)))),
                    stops: Vec::new(),
                });
                self.channels.len() - 1
            });
            if let Some((start, timing)) = step {
                self.channels[i].stops.push(Stop { start, timing, to });
            }
        };
        for v in &spec.initial {
            add(v, None);
        }
        let mut start = 0;
        for step in &spec.steps {
            for v in &step.values {
                add(v, Some((start, step.timing)));
            }
            // The shared decoder/verifier checked the sum before attachment.
            start += step.timing.duration_ms();
        }
        self.duration = start;
        self.advance(now);
    }

    pub fn advance(&mut self, now: Duration) -> bool {
        let elapsed = now.saturating_sub(self.started).as_nanos();
        let period = u128::from(self.duration) * 1_000_000;
        if period == 0 || (!self.looping && elapsed >= period) {
            return false;
        }
        let ms = (elapsed % period) as f64 / 1_000_000.;
        for channel in &self.channels {
            channel.present(ms, &mut self.sample);
        }
        true
    }

    pub fn invalidate(&self, node: NodeId, dirty: &mut FastMap<NodeId, Dirty>) {
        for channel in &self.channels {
            mark(
                dirty,
                TrackKey {
                    node,
                    property: channel.property,
                },
            );
        }
    }
}

impl AnimationRuntime {
    pub(super) fn mask_clip(&mut self, node: NodeId) {
        if !self.lifecycle.exits.is_empty()
            && let Some(clip) = self.clips.get_mut(&node)
        {
            self.channels.remove(&clip.sample);
            self.lifecycle.mask_exit_channels(node, clip);
            self.channels.add(&clip.sample);
        }
    }

    pub fn reduced(&self) -> bool {
        self.reduced
    }

    pub fn attach_clip(&mut self, node: NodeId, style: &Resolved, profile: &FrameProfile) {
        if self.force_reduced(node) {
            return;
        }
        let Some((_, mode)) = style.motion.as_ref().and_then(|m| m.animation.as_ref()) else {
            return;
        };
        let mut clip = ActiveClip {
            started: self.now,
            duration: 0,
            looping: *mode == PlaybackSpec::DecorativeLoop,
            channels: Vec::new(),
            sample: PresentationOverride::default(),
        };
        clip.resolve(style, self.now);
        if clip.duration == 0 {
            return;
        }
        clip.invalidate(node, &mut self.dirty);
        self.lifecycle.mask_exit_channels(node, &mut clip);
        self.channels.add(&clip.sample);
        if let Some(previous) = self.clips.insert(node, clip) {
            self.channels.remove(&previous.sample);
        }
        profile.count(|c| {
            c.animation_tracks_started += 1;
            c.animation_tracks_sampled += 1;
        });
    }
}
