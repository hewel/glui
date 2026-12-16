use glui_bytecode::{EasingSpec, TimingSpec};
use peniko::Color;

pub(super) fn duration_ms(timing: TimingSpec) -> u32 {
    match timing {
        TimingSpec::Tween(ms, _) | TimingSpec::Spring(ms) => ms,
    }
}

fn ease(easing: EasingSpec, t: f64) -> f64 {
    match easing {
        EasingSpec::Linear => t,
        EasingSpec::EaseIn => t.powi(3),
        EasingSpec::EaseOut => 1. - (1. - t).powi(3),
        EasingSpec::EaseInOut => t * t * (3. - 2. * t),
        EasingSpec::CubicBezier(spec) => spec.sample(t),
    }
}

// Compute the transcendental part once per track, not per color channel.
pub(super) enum Sample {
    Start,
    End,
    Tween(f64),
    Spring { t: f64, omega: f64, decay: f64 },
}

impl Sample {
    pub(super) fn at(timing: TimingSpec, t: f64) -> Self {
        let ms = f64::from(duration_ms(timing));
        if t >= ms {
            return Self::End;
        }
        if t <= 0. {
            return Self::Start;
        }
        match timing {
            TimingSpec::Tween(_, easing) => Self::Tween(ease(easing, t / ms)),
            TimingSpec::Spring(_) => {
                let omega = 9. / ms;
                Self::Spring {
                    t,
                    omega,
                    decay: (-omega * t).exp(),
                }
            }
        }
    }

    pub(super) fn channel(&self, from: f32, to: f32, velocity: f32) -> (f32, f32) {
        let (a, b, v) = (f64::from(from), f64::from(to), f64::from(velocity));
        match *self {
            Self::Start => (from, velocity),
            Self::End => (to, 0.),
            Self::Tween(t) => ((a + (b - a) * t) as f32, 0.),
            Self::Spring { t, omega, decay } => {
                let slope = v + omega * (a - b);
                let displacement = a - b + slope * t;
                (
                    (b + displacement * decay) as f32,
                    ((slope - omega * displacement) * decay) as f32,
                )
            }
        }
    }
}

pub(super) fn premultiply(color: Option<Color>) -> [f32; 4] {
    let [r, g, b, a] = color.unwrap_or(Color::TRANSPARENT).components;
    [r * a, g * a, b * a, a]
}

pub(super) fn color([r, g, b, a]: [f32; 4], other: [f32; 4]) -> Color {
    if a <= 0. {
        // Retain the solid endpoint's hue even at the transparent extreme.
        let [r, g, b, a] = other;
        return if a > 0. {
            Color::new([r / a, g / a, b / a, 0.])
        } else {
            Color::TRANSPARENT
        };
    }
    Color::new([r / a, g / a, b / a, a.clamp(0., 1.)])
}
