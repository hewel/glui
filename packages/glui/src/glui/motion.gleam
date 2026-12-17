//// Interruptible animation sampled from elapsed time. Tracks are immutable
//// model values: advance them in update, and render their values in view.

import gleam/float
import gleam/int
import glui/subscription

/// Curves used within a tween or keyframe segment.
pub type Easing {
  Linear
  EaseIn
  EaseOut
  EaseInOut
  CubicBezier(x1: Float, y1: Float, x2: Float, y2: Float)
}

pub type Property {
  Opacity
  Translate
  Rotate
  Scale
  Background
  TextColor
  BorderColor
  InnerBorderColor
}

/// A timed easing curve or a critically damped spring with a settling deadline.
/// A duration of zero (or less) snaps to the target.
pub type Timing {
  Tween(milliseconds: Int, easing: Easing)
  Spring(milliseconds: Int)
}

pub opaque type Value {
  SetOpacity(Int)
  SetTranslate(Int, Int)
  SetTranslateInline(Int)
  SetRotate(Int)
  SetScale(Int)
  SetBgRgba(Int)
  SetBgToken(String)
  SetTextRgba(Int)
  SetTextToken(String)
  SetBorderRgba(Int)
  SetBorderToken(String)
  SetInnerBorderRgba(Int)
  SetInnerBorderToken(String)
  SetTranslatePercent(Int, Int)
  SetTranslateInlinePercent(Int)
}

pub type Step {
  Step(to: List(Value), over: Timing)
}

pub type Clip {
  Clip(from: List(Value), steps: List(Step))
}

pub type Playback {
  Once(run: Int)
  DecorativeLoop
}

/// Animate from the preceding value to this one using a relative duration.
/// Nonpositive durations are instant changes.
pub type Frame {
  Frame(milliseconds: Int, target: Float, easing: Easing)
}

/// An idle value, a running transition, or a sequence of keyframes.
pub opaque type Track {
  Rest(Float)
  Transition(Float, Float, Float, Int, Timing)
  Frames(Float, Int, List(Frame))
}

/// Display geometry in logical units. The caller retains layout ownership.
pub type Rect {
  Rect(x: Float, y: Float, width: Float, height: Float)
}

/// Mount entering elements immediately and keep them mounted until exit ends.
/// Opacity and y offset are presentation values, not layout or hit bounds.
pub type Presence {
  Presence(mounted: Bool, opacity: Float, offset_y: Float)
}

pub fn opacity(percent: Int) -> Value {
  SetOpacity(percent)
}

pub fn translate(x: Int, y: Int) -> Value {
  SetTranslate(x, y)
}

pub fn translate_inline(px: Int) -> Value {
  SetTranslateInline(px)
}

/// Translate by percentages of the element's own width and height.
pub fn translate_percent(x: Int, y: Int) -> Value {
  SetTranslatePercent(x, y)
}

/// Translate by a percentage of the element's width, left in RTL and right in LTR.
pub fn translate_inline_percent(percent: Int) -> Value {
  SetTranslateInlinePercent(percent)
}

pub fn rotate(degrees: Int) -> Value {
  SetRotate(degrees)
}

pub fn scale(percent: Int) -> Value {
  SetScale(percent)
}

pub fn bg_rgba(color: Int) -> Value {
  SetBgRgba(color)
}

pub fn bg_token(name: String) -> Value {
  SetBgToken(name)
}

pub fn text_rgba(color: Int) -> Value {
  SetTextRgba(color)
}

pub fn text_token(name: String) -> Value {
  SetTextToken(name)
}

pub fn border_rgba(color: Int) -> Value {
  SetBorderRgba(color)
}

pub fn border_token(name: String) -> Value {
  SetBorderToken(name)
}

pub fn inner_border_rgba(color: Int) -> Value {
  SetInnerBorderRgba(color)
}

pub fn inner_border_token(name: String) -> Value {
  SetInnerBorderToken(name)
}

/// Omitted properties hold their preceding values for the entire step.
pub fn step(to values: List(Value), over timing: Timing) -> Step {
  Step(values, timing)
}

pub fn clip(from initial: List(Value), steps steps: List(Step)) -> Clip {
  Clip(initial, steps)
}

/// Subscribe to the native host's motion preference (`GLUI_REDUCED_MOTION=1`
/// requests reduced motion). Combine this with any local app preference.
pub fn preference(change: fn(Bool) -> msg) -> subscription.Subscription(msg) {
  subscription.platform("motion", fn(value) { change(value == "reduced") })
}

/// Sample each redraw while a track is running. Use successive differences
/// between monotonic millisecond samples with `advance`.
pub fn ticks(
  running: Bool,
  tick: fn(Int) -> msg,
) -> subscription.Subscription(msg) {
  case running {
    True -> subscription.frame(tick)
    False -> subscription.none()
  }
}

/// Start from a settled value, without a mount animation.
pub fn still(value: Float) -> Track {
  Rest(value)
}

/// Interpolate between numbers without clamping the supplied progress.
pub fn mix(from: Float, to: Float, progress: Float) -> Float {
  from +. { to -. from } *. progress
}

/// Sample an easing curve. Progress is clamped to the inclusive 0–1 range.
pub fn ease(curve: Easing, progress: Float) -> Float {
  let t = float.clamp(progress, 0.0, 1.0)
  let remaining = 1.0 -. t
  case curve {
    Linear -> t
    EaseIn -> t *. t *. t
    EaseOut -> 1.0 -. remaining *. remaining *. remaining
    EaseInOut -> t *. t *. { 3.0 -. 2.0 *. t }
    CubicBezier(x1, y1, x2, y2) -> {
      let parameter = solve(t, unit(x1), unit(x2), t, 0.0, 1.0, 56)
      cubic(parameter, y1, y2)
    }
  }
}

fn unit(x: Float) -> Float {
  case x >. 0.0 {
    False -> 0.0
    True -> float.min(x, 1.0)
  }
}

fn cubic(t: Float, a: Float, b: Float) -> Float {
  let u = 1.0 -. t
  3.0 *. u *. u *. t *. a +. 3.0 *. u *. t *. t *. b +. t *. t *. t
}

// Keep a bracket so flat tangents and out-of-range Newton steps are safe.
fn solve(
  x: Float,
  a: Float,
  b: Float,
  t: Float,
  low: Float,
  high: Float,
  steps: Int,
) -> Float {
  let error = cubic(t, a, b) -. x
  case error == 0.0 || steps == 0 {
    True -> t
    False -> {
      let low = case error <. 0.0 {
        True -> t
        False -> low
      }
      let high = case error >. 0.0 {
        True -> t
        False -> high
      }
      let u = 1.0 -. t
      let slope =
        3.0
        *. {
          u *. u *. a +. 2.0 *. u *. t *. { b -. a } +. t *. t *. { 1.0 -. b }
        }
      let next = case steps > 48 && slope >. 0.0000001 {
        True -> t -. error /. slope
        False -> low
      }
      let next = case next >. low && next <. high {
        True -> next
        False -> { low +. high } *. 0.5
      }
      solve(x, a, b, next, low, high, steps - 1)
    }
  }
}

/// Current displayed value.
pub fn value(track: Track) -> Float {
  case track {
    Rest(value) -> value
    Transition(from, to, velocity, elapsed, timing) ->
      case timing {
        Tween(duration, easing) ->
          mix(from, to, ease(easing, ratio(elapsed, duration)))
        Spring(duration) -> spring_at(from, to, velocity, elapsed, duration).0
      }
    Frames(from, elapsed, [Frame(duration, to, easing), ..]) ->
      mix(from, to, ease(easing, ratio(elapsed, duration)))
    Frames(from, _, []) -> from
  }
}

/// Final value even while a track is in flight.
pub fn target(track: Track) -> Float {
  case track {
    Rest(value) -> value
    Transition(_, to, _, _, _) -> to
    Frames(from, _, frames) -> last_target(from, frames)
  }
}

/// Whether more ticks are required to reach the final value.
pub fn active(track: Track) -> Bool {
  case track {
    Rest(_) -> False
    _ -> True
  }
}

/// Retarget from the displayed value, never from the old endpoint. A spring
/// interrupted by another spring also carries its velocity into the new track.
/// Reduced motion immediately uses the new endpoint.
pub fn retarget(
  track: Track,
  to: Float,
  timing: Timing,
  reduced: Bool,
) -> Track {
  case reduced || duration(timing) <= 0 {
    True -> Rest(to)
    False ->
      case track {
        Transition(_, old_target, _, _, old_timing)
          if old_target == to && old_timing == timing
        -> track
        _ -> {
          let from = value(track)
          let velocity = case track, timing {
            Transition(start, end, initial, elapsed, Spring(duration)),
              Spring(_)
            -> spring_at(start, end, initial, elapsed, duration).1
            _, _ -> 0.0
          }
          case from == to && velocity == 0.0 {
            True -> Rest(to)
            False -> Transition(from, to, velocity, 0, timing)
          }
        }
      }
  }
}

/// Play a finite sequence from the displayed value. Reduced motion lands on
/// the final keyframe immediately. An empty sequence holds the current value.
pub fn keyframes(track: Track, frames: List(Frame), reduced: Bool) -> Track {
  let from = value(track)
  case reduced {
    True -> Rest(last_target(from, frames))
    False -> advance_frames(from, 0, frames, 0)
  }
}

/// Advance by elapsed milliseconds; ignore negative time and skip missed
/// keyframes rather than playing them back. Hold the exact endpoint when done.
pub fn advance(track: Track, milliseconds: Int) -> Track {
  let delta = int.max(milliseconds, 0)
  case track {
    Rest(_) -> track
    Transition(from, to, velocity, elapsed, timing) ->
      case delta >= duration(timing) - elapsed {
        True -> Rest(to)
        False -> Transition(from, to, velocity, elapsed + delta, timing)
      }
    Frames(from, elapsed, frames) ->
      advance_frames(from, elapsed, frames, delta)
  }
}

/// Finish without another tick, for example when reduced motion is enabled
/// while an animation is running.
pub fn finish(track: Track) -> Track {
  Rest(target(track))
}

/// Apply one track to the position and dimensions of a layout box. Use a track
/// bounded by 0 and 1 if the box must stay between the supplied geometries.
pub fn layout(from: Rect, to: Rect, progress: Track) -> Rect {
  let t = value(progress)
  Rect(
    mix(from.x, to.x, t),
    mix(from.y, to.y, t),
    mix(from.width, to.width, t),
    mix(from.height, to.height, t),
  )
}

/// Retarget a 0–1 presence track: enter over 220 ms and exit over 140 ms.
/// Use `still(0.0)` or `still(1.0)` for initial presence without animation.
pub fn reveal(track: Track, visible: Bool, reduced: Bool) -> Track {
  case visible {
    True -> retarget(track, 1.0, Tween(220, EaseOut), reduced)
    False -> retarget(track, 0.0, Tween(140, EaseOut), reduced)
  }
}

/// Calculate mounting, opacity, and a subtle six-pixel movement for a presence
/// track. When exiting, keep the element noninteractive until unmounted.
pub fn presence(track: Track) -> Presence {
  let visible = float.clamp(value(track), 0.0, 1.0)
  Presence(active(track) || visible >. 0.0, visible, 6.0 *. { 1.0 -. visible })
}

fn duration(timing: Timing) -> Int {
  case timing {
    Spring(duration) | Tween(duration, _) -> duration
  }
}

fn ratio(elapsed: Int, duration: Int) -> Float {
  int.to_float(elapsed) /. int.to_float(duration)
}

// Analytic critically damped oscillator, normalized to a time in milliseconds.
// Solving directly keeps irregular timer samples independent of the tick rate.
fn spring_at(
  from: Float,
  to: Float,
  velocity: Float,
  elapsed: Int,
  duration: Int,
) -> #(Float, Float) {
  let t = int.to_float(elapsed)
  let omega = 9.0 /. int.to_float(duration)
  let distance = from -. to
  let slope = velocity +. omega *. distance
  let decay = float.exponential(0.0 -. omega *. t)
  let displacement = distance +. slope *. t
  #(to +. displacement *. decay, { slope -. omega *. displacement } *. decay)
}

fn last_target(from: Float, frames: List(Frame)) -> Float {
  case frames {
    [] -> from
    [Frame(_, to, _), ..rest] -> last_target(to, rest)
  }
}

fn advance_frames(
  from: Float,
  elapsed: Int,
  frames: List(Frame),
  delta: Int,
) -> Track {
  case frames {
    [] -> Rest(from)
    [Frame(duration, to, _), ..rest] -> {
      let left = int.max(duration, 0) - elapsed
      case delta >= left {
        True -> advance_frames(to, 0, rest, delta - left)
        False -> Frames(from, elapsed + delta, frames)
      }
    }
  }
}
