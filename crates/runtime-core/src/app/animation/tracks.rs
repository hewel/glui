use super::lifecycle::ExitTicket;
use super::presentation::{PresentationOverride, Presented};
use super::sampling::{Sample, color, premultiply};
use crate::Duration;
use crate::app::style::ResolvedKeyValue;
use crate::app::{NodeId, style::Resolved};
use MotionProperty::*;
use glui_bytecode::{MotionProperty, TimingSpec};

pub(super) const PROPERTIES: [MotionProperty; MotionProperty::COUNT] = [
    Opacity,
    Translate,
    Rotate,
    Scale,
    Background,
    TextColor,
    BorderColor,
    InnerBorderColor,
];

#[derive(Clone, Copy, Hash, PartialEq, Eq)]
pub(super) struct TrackKey {
    pub node: NodeId,
    pub property: MotionProperty,
}

#[derive(Clone, Copy)]
pub(crate) enum InvalidationKind {
    Paint,
    Geometry,
    Layout,
}

impl TrackKey {
    pub fn invalidation(self) -> InvalidationKind {
        match self.property {
            Translate | Rotate | Scale => InvalidationKind::Geometry,
            _ => InvalidationKind::Paint,
        }
    }

    pub fn changed(self, old: &Resolved, new: &Resolved) -> bool {
        match self.property {
            Opacity => old.opacity != new.opacity,
            Translate => {
                old.translate != new.translate || old.translate_percent != new.translate_percent
            }
            Rotate => old.rotate != new.rotate,
            Scale => old.scale.unwrap_or(1.) != new.scale.unwrap_or(1.),
            Background => old.bg != new.bg,
            TextColor => old.ink != new.ink,
            BorderColor => old.border_colors != new.border_colors,
            InnerBorderColor => old.inner_border_colors() != new.inner_border_colors(),
        }
    }
}

// A scalar, translation or premultiplied color fits in one segment. Only
// independently colored border sides require additional storage.
impl ResolvedKeyValue {
    pub(super) fn channels(self) -> [f32; 4] {
        match self {
            Self::Scalar(x) | Self::Inline(x) => [x, 0., 0., 0.],
            Self::Translation(x, y) => [x, y, 0., 0.],
            Self::TranslationPercent(x, y) => [0., 0., x, y],
            Self::InlinePercent(x) => [0., 0., x, 0.],
            Self::Color(color) => premultiply(Some(color)),
        }
    }
}

#[derive(Default)]
pub(super) struct Segment {
    pub from: [f32; 4],
    pub to: [f32; 4],
    pub velocity: [f32; 4],
}

impl Segment {
    pub fn target(style: &Resolved, property: MotionProperty, side: usize) -> [f32; 4] {
        match property {
            Opacity => [style.opacity.unwrap_or(1.), 0., 0., 0.],
            Translate => [
                style.translate.0,
                style.translate.1,
                style.translate_percent.0,
                style.translate_percent.1,
            ],
            Rotate => [style.rotate, 0., 0., 0.],
            Scale => [style.scale.unwrap_or(1.), 0., 0., 0.],
            Background => premultiply(style.bg),
            TextColor => premultiply(style.ink),
            BorderColor => premultiply(style.border_colors[side]),
            InnerBorderColor => premultiply(style.inner_border_colors()[side]),
        }
    }

    fn channel(&self, sample: &Sample, i: usize) -> (f32, f32) {
        sample.channel(self.from[i], self.to[i], self.velocity[i])
    }

    fn color(&self, sample: &Sample) -> peniko::Color {
        color(
            std::array::from_fn(|i| self.channel(sample, i).0),
            if self.to[3] > 0. { self.to } else { self.from },
        )
    }
}

pub(super) struct ActiveTrack {
    pub start_at: Duration,
    pub end_at: Duration,
    pub entering: bool,
    pub exit: Option<ExitTicket>,
    timing: TimingSpec,
    first: Segment,
    sides: Option<Box<[Segment; 3]>>,
}

impl ActiveTrack {
    pub fn new(
        property: MotionProperty,
        old: &Resolved,
        new: &Resolved,
        timing: TimingSpec,
        now: Duration,
        previous: Option<Self>,
    ) -> Self {
        let start_at = now.saturating_add(Duration::from_millis(new.delay_ms(property).into()));
        let end_at = start_at.saturating_add(Duration::from_millis(timing.duration_ms().into()));
        let initial = previous.is_none();
        let mut track = previous.unwrap_or_else(|| Self {
            entering: false,
            exit: None,
            start_at,
            end_at,
            timing,
            first: Segment {
                to: Segment::target(old, property, 0),
                ..Default::default()
            },
            sides: matches!(property, BorderColor | InnerBorderColor).then(|| {
                Box::new(std::array::from_fn(|i| Segment {
                    to: Segment::target(old, property, i + 1),
                    ..Default::default()
                }))
            }),
        });
        let sample = if initial {
            Sample::End
        } else {
            track.sample(now)
        };
        let carry = now >= track.start_at
            && matches!(
                (track.timing, timing),
                (TimingSpec::Spring(_), TimingSpec::Spring(_))
            );
        let retarget = |segment: &mut Segment, side| {
            for i in 0..4 {
                let (value, velocity) = segment.channel(&sample, i);
                segment.from[i] = value;
                segment.velocity[i] = if carry { velocity } else { 0. };
            }
            segment.to = Segment::target(new, property, side);
        };
        retarget(&mut track.first, 0);
        if let Some(sides) = &mut track.sides {
            for (i, side) in sides.iter_mut().enumerate() {
                retarget(side, i + 1);
            }
        }
        track.entering = false;
        track.exit = None;
        track.start_at = start_at;
        track.end_at = end_at;
        track.timing = timing;
        track
    }

    pub fn enter(
        property: MotionProperty,
        style: &Resolved,
        value: ResolvedKeyValue,
        timing: TimingSpec,
        now: Duration,
    ) -> Self {
        let segment = |side| Segment {
            from: value.channels(),
            to: Segment::target(style, property, side),
            ..Default::default()
        };
        Self {
            entering: true,
            exit: None,
            start_at: now,
            end_at: now.saturating_add(Duration::from_millis(timing.duration_ms().into())),
            timing,
            first: segment(0),
            sides: matches!(property, BorderColor | InnerBorderColor)
                .then(|| Box::new(std::array::from_fn(|i| segment(i + 1)))),
        }
    }

    // Read the visible value, including a held endpoint or a keyframe sample.
    pub fn lifecycle(
        property: MotionProperty,
        current: Presented<'_>,
        style: &Resolved,
        exit: Option<(ExitTicket, ResolvedKeyValue)>,
        timing: TimingSpec,
        now: Duration,
    ) -> Self {
        let segment = |side| {
            let from = match property {
                Opacity => ResolvedKeyValue::Scalar(current.opacity().unwrap_or(1.)).channels(),
                Translate => {
                    let (x, y) = current.translate();
                    let (px, py) = current.translate_percent();
                    [x, y, px, py]
                }
                Rotate => ResolvedKeyValue::Scalar(current.rotate()).channels(),
                Scale => ResolvedKeyValue::Scalar(current.scale().unwrap_or(1.)).channels(),
                Background => premultiply(current.bg()),
                TextColor => premultiply(current.ink_override().or(current.style.ink)),
                BorderColor => premultiply(current.border_colors()[side]),
                InnerBorderColor => premultiply(current.inner_border_colors()[side]),
            };
            Segment {
                from,
                to: exit.map_or_else(
                    || Segment::target(style, property, side),
                    |(_, v)| v.channels(),
                ),
                ..Default::default()
            }
        };
        Self {
            entering: exit.is_none(),
            exit: exit.map(|(ticket, _)| ticket),
            start_at: now,
            end_at: now.saturating_add(Duration::from_millis(timing.duration_ms().into())),
            timing,
            first: segment(0),
            sides: matches!(property, BorderColor | InnerBorderColor)
                .then(|| Box::new(std::array::from_fn(|i| segment(i + 1)))),
        }
    }

    fn sample(&self, now: Duration) -> Sample {
        if now < self.start_at {
            return Sample::Start;
        }
        Sample::at(self.timing, (now - self.start_at).as_secs_f64() * 1000.)
    }

    pub fn present(&self, now: Duration, property: MotionProperty, out: &mut PresentationOverride) {
        self.first
            .write(self.sides.as_deref(), self.sample(now), property, out);
        if now < self.start_at || now >= self.end_at {
            out.active &= !(1 << property.index());
        }
    }
}

impl Segment {
    pub fn write(
        &self,
        sides: Option<&[Segment; 3]>,
        sample: Sample,
        property: MotionProperty,
        out: &mut PresentationOverride,
    ) {
        let value = |i| self.channel(&sample, i).0;
        out.active |= 1 << property.index();
        match property {
            Opacity => out.opacity = Some(value(0).clamp(0., 1.)),
            Translate => {
                out.translate = Some((value(0), value(1)));
                out.translate_percent = Some((value(2), value(3)));
            }
            Rotate => out.rotate = Some(value(0)),
            Scale => out.scale = Some(value(0)),
            Background => out.background = Some(self.color(&sample)),
            TextColor => out.ink = Some(self.color(&sample)),
            BorderColor | InnerBorderColor => {
                let colors = std::array::from_fn(|i| {
                    let segment = if i == 0 { self } else { &sides.unwrap()[i - 1] };
                    (segment.from[3] != 0. || segment.to[3] != 0.).then(|| segment.color(&sample))
                });
                if property == BorderColor {
                    out.border_colors = Some(colors);
                } else {
                    out.inner_border_colors = Some(colors);
                }
            }
        }
    }
}
