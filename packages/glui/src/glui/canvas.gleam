//// Native vector drawing for any UI node. Drawings are retained by the host;
//// there is no script or drawing callback to run during paint.

import gleam/float
import gleam/int
import gleam/list
import gleam/string
import glui

/// A point in the active user coordinate space, with positive y down.
pub type Point {
  Point(x: Float, y: Float)
}

/// How drawing coordinates map into the padded content box.
/// `Logical` uses logical pixels from the top left; `Centered` uses logical
/// pixels from the center. `Contain` fits a virtual box without distorting it;
/// `Stretch` fits it independently on both axes. All spaces clip to the box.
pub type Space {
  Logical
  Centered
  Contain(width: Float, height: Float)
  Stretch(width: Float, height: Float)
}

/// Segments use absolute user coordinates, not offsets from the previous point.
/// `MoveTo` begins another contour; `Close` closes the current contour.
pub type Segment {
  MoveTo(Point)
  LineTo(Point)
  QuadraticTo(control: Point, end: Point)
  CubicTo(first_control: Point, second_control: Point, end: Point)
  Close
}

/// One or more contours. Open contours are implicitly closed for fills only.
pub opaque type Path {
  Path(start: Point, segments: List(Segment))
}

/// Select how overlapping contours determine which regions are inside.
pub type FillRule {
  NonZero
  EvenOdd
}

/// End shape of an open stroked path.
pub type Cap {
  ButtCap
  RoundCap
  SquareCap
}

/// Corner shape at adjoining stroke segments.
pub type Join {
  BevelJoin
  RoundJoin
  MiterJoin
}

/// Stroke width is measured in user coordinates before transforms.
pub type StrokeStyle {
  StrokeStyle(width: Float, cap: Cap, join: Join)
}

/// An sRGB color with byte alpha.
pub opaque type Color {
  Color(Int)
}

/// Mark a gradient stop at a normalized position between 0 and 1.
pub type Stop {
  Stop(offset: Float, color: Color)
}

/// Fill or stroke paint. A gradient needs 2–64 stops in nondecreasing order.
/// Linear endpoints must differ and radial radii must be positive.
pub type Brush {
  Solid(Color)
  Linear(from: Point, to: Point, stops: List(Stop))
  Radial(center: Point, radius: Float, stops: List(Stop))
}

/// Affine matrix: x′ = a*x + c*y + x, y′ = b*x + d*y + y.
/// Transforms compose with their parent and must be invertible.
pub type Transform {
  Transform(a: Float, b: Float, c: Float, d: Float, x: Float, y: Float)
}

/// A fill, stroke, or scoped group of drawings.
pub opaque type Drawing {
  Fill(Path, FillRule, Brush)
  Stroke(Path, StrokeStyle, Brush)
  Clip(Path, FillRule, List(Drawing))
  Transformed(Transform, List(Drawing))
}

/// Begin a contour at a point. A drawable path needs at least one line or curve.
pub fn path(start: Point, segments: List(Segment)) -> Path {
  Path(start, segments)
}

/// A closed rectangle starting at its top-left corner.
pub fn rect(x: Float, y: Float, width: Float, height: Float) -> Path {
  path(Point(x, y), [
    LineTo(Point(x +. width, y)),
    LineTo(Point(x +. width, y +. height)),
    LineTo(Point(x, y +. height)),
    Close,
  ])
}

/// A closed circular contour, approximated with four cubic Bézier segments.
pub fn circle(center: Point, radius: Float) -> Path {
  let Point(x, y) = center
  let k = radius *. 0.5522847498
  let left = x -. radius
  let right = x +. radius
  let top = y -. radius
  let bottom = y +. radius
  path(Point(right, y), [
    CubicTo(Point(right, y +. k), Point(x +. k, bottom), Point(x, bottom)),
    CubicTo(Point(x -. k, bottom), Point(left, y +. k), Point(left, y)),
    CubicTo(Point(left, y -. k), Point(x -. k, top), Point(x, top)),
    CubicTo(Point(x +. k, top), Point(right, y -. k), Point(right, y)),
    Close,
  ])
}

/// Convert a packed 0xRRGGBB literal to opaque sRGB.
pub fn rgb(value: Int) -> Color {
  rgba(value, 255)
}

/// Convert packed 0xRRGGBB and an alpha byte (0 transparent, 255 opaque).
/// Alpha is clamped to the byte range; high color bits are ignored.
pub fn rgba(value: Int, alpha: Int) -> Color {
  Color(int.bitwise_and(value, 0xffffff) * 256 + int.clamp(alpha, 0, 255))
}

/// Fill the interior of a path using the specified winding rule.
pub fn fill(path: Path, rule: FillRule, brush: Brush) -> Drawing {
  Fill(path, rule, brush)
}

/// Stroke the centerline of a path without changing its geometry.
pub fn stroke(path: Path, style: StrokeStyle, brush: Brush) -> Drawing {
  Stroke(path, style, brush)
}

/// Clip only these drawings to the path. Nested clips intersect.
pub fn clip(path: Path, rule: FillRule, children: List(Drawing)) -> Drawing {
  Clip(path, rule, children)
}

/// Apply an affine transform only to these drawings, including their brushes.
pub fn transform(matrix: Transform, children: List(Drawing)) -> Drawing {
  Transformed(matrix, children)
}

/// Paint in list order, behind the node's text and children. Layout and hit
/// testing still use the node, not individual paths; assign its size, label,
/// and event handlers as usual. Invalid geometry fails scene validation rather
/// than committing a partial drawing. Keep lists to 256 KiB, 4,096 commands,
/// 16,384 path points, and 32 nested groups; use finite coordinates within ±1e6.
pub fn draw(
  node: glui.Node(msg),
  space: Space,
  drawings: List(Drawing),
) -> glui.Node(msg) {
  glui.attr(node, "canvas", "v1 " <> encode_space(space) <> encode(drawings))
}

fn encode_space(space: Space) -> String {
  case space {
    Logical -> "logical"
    Centered -> "center"
    Contain(width, height) -> "contain" <> numbers([width, height])
    Stretch(width, height) -> "stretch" <> numbers([width, height])
  }
}

fn encode(drawings: List(Drawing)) -> String {
  drawings |> list.map(encode_drawing) |> string.concat
}

fn encode_drawing(drawing: Drawing) -> String {
  case drawing {
    Fill(path, rule, brush) ->
      "\nfill " <> encode_rule(rule) <> encode_brush(brush) <> encode_path(path)
    Stroke(path, StrokeStyle(width, cap, join), brush) ->
      "\nstroke"
      <> number(width)
      <> encode_cap(cap)
      <> encode_join(join)
      <> encode_brush(brush)
      <> encode_path(path)
    Clip(path, rule, children) ->
      "\nclip "
      <> encode_rule(rule)
      <> encode_path(path)
      <> encode(children)
      <> "\nend"
    Transformed(Transform(a, b, c, d, x, y), children) ->
      "\ntransform"
      <> numbers([a, b, c, d, x, y])
      <> encode(children)
      <> "\nend"
  }
}

fn encode_rule(rule: FillRule) -> String {
  case rule {
    NonZero -> "nonzero"
    EvenOdd -> "evenodd"
  }
}

fn encode_cap(cap: Cap) -> String {
  case cap {
    ButtCap -> " butt"
    RoundCap -> " round"
    SquareCap -> " square"
  }
}

fn encode_join(join: Join) -> String {
  case join {
    BevelJoin -> " bevel"
    RoundJoin -> " round"
    MiterJoin -> " miter"
  }
}

fn encode_brush(brush: Brush) -> String {
  case brush {
    Solid(color) -> " solid" <> encode_color(color)
    Linear(from, to, stops) ->
      " linear" <> encode_point(from) <> encode_point(to) <> encode_stops(stops)
    Radial(center, radius, stops) ->
      " radial" <> encode_point(center) <> number(radius) <> encode_stops(stops)
  }
}

fn encode_stops(stops: List(Stop)) -> String {
  " "
  <> int.to_string(list.length(stops))
  <> string.concat(
    list.map(stops, fn(stop) { number(stop.offset) <> encode_color(stop.color) }),
  )
}

fn encode_color(color: Color) -> String {
  let Color(value) = color
  " " <> int.to_string(value)
}

fn encode_path(path: Path) -> String {
  let Path(start, segments) = path
  " M"
  <> encode_point(start)
  <> string.concat(list.map(segments, encode_segment))
}

fn encode_segment(segment: Segment) -> String {
  case segment {
    MoveTo(point) -> " M" <> encode_point(point)
    LineTo(point) -> " L" <> encode_point(point)
    QuadraticTo(control, end) ->
      " Q" <> encode_point(control) <> encode_point(end)
    CubicTo(first, second, end) ->
      " C" <> encode_point(first) <> encode_point(second) <> encode_point(end)
    Close -> " Z"
  }
}

fn encode_point(point: Point) -> String {
  number(point.x) <> number(point.y)
}

fn numbers(values: List(Float)) -> String {
  values |> list.map(number) |> string.concat
}

fn number(value: Float) -> String {
  " " <> float.to_string(value)
}
