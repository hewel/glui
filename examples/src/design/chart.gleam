import gleam/float
import gleam/int
import gleam/list
import glui/canvas as c
import glui/motion

/// Week selectors for the demonstration's synthetic revision counts.
pub type Period {
  ThisWeek
  LastWeek
}

/// Six daily counts on a common 0–100 scale.
pub fn counts(period: Period) -> List(Int) {
  case period {
    ThisWeek -> [34, 48, 43, 70, 84, 61]
    LastWeek -> [23, 41, 35, 58, 66, 49]
  }
}

/// Display the latest interpolation for chart geometry, not for numeric labels.
pub fn sample(
  from: List(Float),
  period: Period,
  blend: motion.Track,
) -> List(Float) {
  let to = list.map(counts(period), int.to_float)
  case motion.active(blend) {
    False -> to
    True -> {
      let progress = motion.value(blend)
      list.map(list.zip(from, to), fn(pair) {
        motion.mix(pair.0, pair.1, progress)
      })
    }
  }
}

/// Draw a clipped 360×160 chart, with an optional animated observation marker.
pub fn drawings(
  values: List(Float),
  marker: motion.Track,
  pulse: motion.Track,
) -> List(c.Drawing) {
  let points =
    values
    |> list.index_map(fn(value, index) {
      c.Point(30.0 +. 60.0 *. int.to_float(index), 142.0 -. 1.26 *. value)
    })
  let grid =
    list.map([16.0, 47.5, 79.0, 110.5, 142.0], fn(y) {
      c.stroke(
        c.path(c.Point(0.0, y), [c.LineTo(c.Point(360.0, y))]),
        c.StrokeStyle(1.0, c.ButtCap, c.BevelJoin),
        solid(0xd9e6dd),
      )
    })
  case points {
    [] -> grid
    [first, ..rest] -> {
      let #(last, peak) =
        list.fold(rest, #(first, first), fn(found, point) {
          #(point, case point.y <. found.1.y {
            True -> point
            False -> found.1
          })
        })
      let steps = list.map(rest, c.LineTo)
      let area =
        c.path(
          first,
          list.append(steps, [
            c.LineTo(c.Point(last.x, 142.0)),
            c.LineTo(c.Point(first.x, 142.0)),
            c.Close,
          ]),
        )
      let curve = c.path(first, steps)
      let dots =
        list.map(points, fn(point) {
          c.fill(c.circle(point, 2.8), c.NonZero, solid(0x235c50))
        })
      let layers = [
        c.fill(
          area,
          c.NonZero,
          c.Linear(c.Point(0.0, 14.0), c.Point(0.0, 142.0), [
            c.Stop(0.0, c.rgba(0x61aa8e, 127)),
            c.Stop(1.0, c.rgba(0x61aa8e, 15)),
          ]),
        ),
        c.stroke(
          curve,
          c.StrokeStyle(2.25, c.RoundCap, c.RoundJoin),
          solid(0x235c50),
        ),
        ..list.append(dots, peak_marker(peak, marker, pulse))
      ]
      list.append(grid, [
        c.clip(c.rect(0.0, 0.0, 360.0, 144.0), c.NonZero, layers),
      ])
    }
  }
}

fn peak_marker(
  point: c.Point,
  track: motion.Track,
  pulse: motion.Track,
) -> List(c.Drawing) {
  let presence = motion.presence(track)
  case presence.mounted {
    False -> []
    True -> {
      let opacity = presence.opacity
      let alpha = float.round(255.0 *. opacity)
      let ink = c.Solid(c.rgba(0x9a642b, alpha))
      let at = c.Point(point.x, point.y +. presence.offset_y)
      let energy = motion.value(pulse)
      let halo = case energy >. 0.0 {
        False -> []
        True -> [
          c.fill(
            c.circle(at, 9.0 +. energy *. 7.0),
            c.NonZero,
            c.Solid(c.rgba(0xdca05e, float.round(100.0 *. opacity *. energy))),
          ),
        ]
      }
      [
        c.stroke(
          c.path(c.Point(at.x, at.y +. 6.0), [c.LineTo(c.Point(at.x, 142.0))]),
          c.StrokeStyle(1.0, c.RoundCap, c.RoundJoin),
          c.Solid(c.rgba(0x9a642b, alpha / 2)),
        ),
        ..list.append(halo, [
          c.fill(c.circle(at, 5.4), c.NonZero, c.Solid(c.rgba(0xfff7e6, alpha))),
          c.stroke(
            c.circle(at, 5.4),
            c.StrokeStyle(1.7, c.RoundCap, c.RoundJoin),
            ink,
          ),
        ])
      ]
    }
  }
}

fn solid(rgb: Int) -> c.Brush {
  c.Solid(c.rgb(rgb))
}
