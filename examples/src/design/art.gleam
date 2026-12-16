import gleam/float
import gleam/int
import gleam/list
import glui/canvas as c
import glui/motion

const landscape = motion.Rect(-132.0, -88.0, 264.0, 176.0)

const portrait = motion.Rect(-94.0, -112.0, 188.0, 224.0)

const hairline = c.StrokeStyle(1.0, c.ButtCap, c.RoundJoin)

/// Draw the poster and its inspection guides around the viewport's origin.
pub fn drawings(
  x: Float,
  y: Float,
  zoom: Float,
  proportions: motion.Track,
  guides: motion.Track,
) -> List(c.Drawing) {
  // Batch the drafting grid as one stroke, not one draw command per rule.
  let grid =
    c.path(c.Point(-600.0, -144.0), [
      c.LineTo(c.Point(600.0, -144.0)),
      ..grid_segments(-24, [])
    ])
  let box = motion.layout(landscape, portrait, proportions)
  let outline = c.rect(box.x, box.y, box.width, box.height)
  let art =
    c.transform(
      c.Transform(box.width /. 264.0, 0.0, 0.0, box.height /. 176.0, 0.0, 0.0),
      poster(),
    )
  let artwork = [
    c.fill(
      c.rect(box.x +. 3.0, box.y +. 5.0, box.width, box.height),
      c.NonZero,
      solid(0x050506),
    ),
    c.clip(outline, c.NonZero, [art]),
    c.stroke(outline, hairline, solid(0x3a3a42)),
    ..inspection(box, guides)
  ]
  [
    c.stroke(grid, hairline, solid(0x1c1c20)),
    c.transform(c.Transform(zoom, 0.0, 0.0, zoom, x, y), artwork),
  ]
}

fn grid_segments(step: Int, segments: List(c.Segment)) -> List(c.Segment) {
  case step {
    25 -> segments
    _ -> {
      let at = int.to_float(step * 24)
      let vertical = [
        c.MoveTo(c.Point(at, -156.0)),
        c.LineTo(c.Point(at, 156.0)),
        ..segments
      ]
      let next = case step > -6 && step < 7 {
        True -> [
          c.MoveTo(c.Point(-600.0, at)),
          c.LineTo(c.Point(600.0, at)),
          ..vertical
        ]
        False -> vertical
      }
      grid_segments(step + 1, next)
    }
  }
}

fn poster() -> List(c.Drawing) {
  let coast =
    c.path(c.Point(-150.0, 25.0), [
      c.CubicTo(
        c.Point(-86.0, -15.0),
        c.Point(-45.0, -11.0),
        c.Point(3.0, -24.0),
      ),
      c.CubicTo(
        c.Point(60.0, -41.0),
        c.Point(94.0, -76.0),
        c.Point(153.0, -64.0),
      ),
      c.LineTo(c.Point(160.0, 99.0)),
      c.LineTo(c.Point(-154.0, 100.0)),
      c.Close,
    ])
  let swell =
    c.path(c.Point(-153.0, 84.0), [
      c.CubicTo(c.Point(-79.0, 29.0), c.Point(-48.0, 60.0), c.Point(14.0, 39.0)),
      c.CubicTo(c.Point(67.0, 20.0), c.Point(94.0, -6.0), c.Point(152.0, -1.0)),
      c.LineTo(c.Point(160.0, 103.0)),
      c.LineTo(c.Point(-153.0, 103.0)),
      c.Close,
    ])
  let foam =
    list.map([0.0, 13.0, 27.0], fn(step) {
      c.stroke(
        c.path(c.Point(-149.0, 56.0 +. step), [
          c.CubicTo(
            c.Point(-82.0, 15.0 +. step),
            c.Point(-46.0, 26.0 +. step),
            c.Point(13.0, 6.0 +. step),
          ),
          c.CubicTo(
            c.Point(62.0, -10.0 +. step),
            c.Point(95.0, -42.0 +. step),
            c.Point(146.0, -37.0 +. step),
          ),
        ]),
        c.StrokeStyle(1.1, c.RoundCap, c.RoundJoin),
        c.Solid(c.rgba(0xe8e5de, 165)),
      )
    })
  [
    c.fill(
      c.rect(-132.0, -88.0, 264.0, 176.0),
      c.NonZero,
      c.Linear(c.Point(0.0, -88.0), c.Point(0.0, 68.0), [
        c.Stop(0.0, c.rgb(0xe8e5de)),
        c.Stop(1.0, c.rgb(0xd2cec4)),
      ]),
    ),
    c.fill(
      c.circle(c.Point(56.0, -38.0), 23.0),
      c.NonZero,
      c.Radial(c.Point(50.0, -46.0), 28.0, [
        c.Stop(0.0, c.rgb(0xea6a42)),
        c.Stop(0.6, c.rgb(0xd9532f)),
        c.Stop(1.0, c.rgb(0xb83b1c)),
      ]),
    ),
    c.fill(
      coast,
      c.NonZero,
      c.Linear(c.Point(-90.0, -34.0), c.Point(96.0, 83.0), [
        c.Stop(0.0, c.rgb(0x2c2c32)),
        c.Stop(0.55, c.rgb(0x1c1c20)),
        c.Stop(1.0, c.rgb(0x121215)),
      ]),
    ),
    c.fill(
      swell,
      c.NonZero,
      c.Linear(c.Point(-40.0, 4.0), c.Point(20.0, 89.0), [
        c.Stop(0.0, c.rgb(0x222227)),
        c.Stop(1.0, c.rgb(0x101013)),
      ]),
    ),
    ..foam
  ]
}

fn inspection(box: motion.Rect, track: motion.Track) -> List(c.Drawing) {
  let presence = motion.presence(track)
  case presence.mounted {
    False -> []
    True -> {
      let ink =
        c.Solid(c.rgba(0xd9532f, float.round(presence.opacity *. 255.0)))
      let x0 = box.x -. 5.0
      let x1 = box.x +. box.width +. 5.0
      let y0 = box.y -. 5.0
      let y1 = box.y +. box.height +. 5.0
      let corners =
        list.map(
          [c.Point(x0, y0), c.Point(x1, y0), c.Point(x0, y1), c.Point(x1, y1)],
          fn(p) {
            c.fill(c.rect(p.x -. 2.5, p.y -. 2.5, 5.0, 5.0), c.NonZero, ink)
          },
        )
      [
        c.transform(c.Transform(1.0, 0.0, 0.0, 1.0, 0.0, presence.offset_y), [
          c.stroke(c.rect(x0, y0, x1 -. x0, y1 -. y0), hairline, ink),
          ..corners
        ]),
      ]
    }
  }
}

fn solid(color: Int) -> c.Brush {
  c.Solid(c.rgb(color))
}
