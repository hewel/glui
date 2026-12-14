import gleam/int
import gleam/list
import gleam/option.{type Option, None, Some}
import gleam/string
import glui
import glui/i18n
import glui/style as s

/// Logical pixels, relative to the associated node unless stated otherwise.
pub type Point {
  Point(x: Int, y: Int)
}

/// `origin` is source-local at press, `position` is receiver-local now, and
/// `delta` is total pointer travel. Travel is stable even if layout moves.
pub type DragSample {
  DragSample(position: Point, origin: Point, delta: Point)
}

/// A primary press becomes a drag after moving more than four logical pixels.
/// Escape, focus loss, or an unavailable source cancels the capture.
pub type DragEvent {
  Began(DragSample)
  Moved(DragSample)
  Ended(DragSample)
  Cancelled(DragSample)
}

/// Events at the nearest eligible drop target. `source` is the source's UI ID.
/// Leave clears the preview on departure or cancellation. Dropped replaces
/// the last preview when the user releases on the target.
pub type DropEvent {
  DragEntered(source: String, sample: DragSample)
  DragLeft(source: String, sample: DragSample)
  Dropped(source: String, sample: DragSample)
}

/// Capture primary-button drags originating on this surface, even when the
/// pointer leaves its bounds. Use a stable node while a gesture is active.
/// Keep initial state on Began, preview on Moved, and restore it on Cancelled.
pub fn capture(
  node: glui.Node(msg),
  change: fn(DragEvent) -> msg,
) -> glui.Node(msg) {
  node
  |> glui.attr("gesture_scope", "true")
  |> glui.on("drag_start", fn(data) { change(Began(sample(data))) })
  |> glui.listen("drag", False, fn(data) {
    #(change(Moved(sample(data))), True)
  })
  |> glui.on("drag_end", fn(data) { change(Ended(sample(data))) })
  |> glui.on("drag_cancel", fn(data) { change(Cancelled(sample(data))) })
}

/// Capture a gesture and make it eligible to drop on other nodes. Use a
/// unique, nonempty `id`; the destination receives it independently of the
/// application's preview state. On release outside a target, no drop occurs.
/// A translucent copy follows the pointer. Hold near a scrollable edge to
/// scroll while dragging. Use `without_drag_ghost` for a custom preview.
pub fn drag_source(
  node: glui.Node(msg),
  id: String,
  change: fn(DragEvent) -> msg,
) -> glui.Node(msg) {
  node
  |> glui.id(id)
  |> glui.attr("drag_source", "true")
  |> capture(change)
}

/// Hide the automatic preview without disabling drops or edge scrolling.
pub fn without_drag_ghost(node: glui.Node(msg)) -> glui.Node(msg) {
  glui.attr(node, "drag_ghost", "none")
}

/// Receive drops and previews on this surface. Enable or disable the node as
/// a whole with `glui.disabled`, or reject a particular source in your update.
pub fn drop_target(
  node: glui.Node(msg),
  change: fn(DropEvent) -> msg,
) -> glui.Node(msg) {
  node
  |> glui.listen("drop_enter", False, fn(data) {
    let #(source, drag) = drop_sample(data)
    #(change(DragEntered(source, drag)), True)
  })
  |> glui.listen("drop_leave", False, fn(data) {
    let #(source, drag) = drop_sample(data)
    #(change(DragLeft(source, drag)), True)
  })
  |> glui.listen("drop", False, fn(data) {
    let #(source, drag) = drop_sample(data)
    #(change(Dropped(source, drag)), True)
  })
}

/// Consume scrolling on the given surface. The sample is a rounded logical
/// delta: right and down are positive. For native scroll fallthrough, use a
/// `wheel` listener with `decode_wheel` and return False.
pub fn wheel(node: glui.Node(msg), change: fn(Point) -> msg) -> glui.Node(msg) {
  glui.listen(node, "wheel", False, fn(data) {
    let assert Ok(delta) = decode_wheel(data)
    #(change(delta), True)
  })
}

/// Decode `wheel` data for a custom bubbling listener.
pub fn decode_wheel(data: String) -> Result(Point, Nil) {
  case string.split(data, ",") {
    [x, y] -> point(x, y)
    _ -> Error(Nil)
  }
}

/// Decode a raw `drag_start`, `drag`, `drag_end`, or `drag_cancel` event.
pub fn decode_drag(data: String) -> Result(DragSample, Nil) {
  case string.split(data, ",") {
    [x, y, dx, dy, ox, oy] -> decode_sample(x, y, dx, dy, ox, oy)
    _ -> Error(Nil)
  }
}

fn sample(data: String) -> DragSample {
  let assert Ok(drag) = decode_drag(data)
  drag
}

fn drop_sample(data: String) -> #(String, DragSample) {
  let assert [x, y, dx, dy, ox, oy, ..id] = string.split(data, ",")
  let assert Ok(drag) = decode_sample(x, y, dx, dy, ox, oy)
  #(string.join(id, ","), drag)
}

fn decode_sample(
  x: String,
  y: String,
  dx: String,
  dy: String,
  ox: String,
  oy: String,
) -> Result(DragSample, Nil) {
  case point(x, y), point(dx, dy), point(ox, oy) {
    Ok(position), Ok(delta), Ok(origin) ->
      Ok(DragSample(position, origin, delta))
    _, _, _ -> Error(Nil)
  }
}

fn point(x: String, y: String) -> Result(Point, Nil) {
  case int.parse(x), int.parse(y) {
    Ok(x), Ok(y) -> Ok(Point(x, y))
    _, _ -> Error(Nil)
  }
}

/// Reorder unique keyed items, inserting before an existing key or at the end
/// (`None`). An unknown source or destination returns Error without a change.
pub fn reorder(
  items: List(item),
  key: fn(item) -> k,
  moving: k,
  before: Option(k),
) -> Result(List(item), Nil) {
  case before == Some(moving) {
    True ->
      case list.any(items, fn(item) { key(item) == moving }) {
        True -> Ok(items)
        False -> Error(Nil)
      }
    False ->
      case extract(items, key, moving, []) {
        Ok(#(item, rest)) -> insert(rest, item, key, before, [])
        Error(_) -> Error(Nil)
      }
  }
}

/// Transfer an item between distinct lists. Destination keys must be unique;
/// duplicate or missing keys leave both lists unchanged and return Error.
pub fn transfer(
  from: List(item),
  to: List(item),
  key: fn(item) -> k,
  moving: k,
  before: Option(k),
) -> Result(#(List(item), List(item)), Nil) {
  case list.any(to, fn(item) { key(item) == moving }) {
    True -> Error(Nil)
    False ->
      case extract(from, key, moving, []) {
        Ok(#(item, rest)) ->
          case insert(to, item, key, before, []) {
            Ok(destination) -> Ok(#(rest, destination))
            Error(_) -> Error(Nil)
          }
        Error(_) -> Error(Nil)
      }
  }
}

fn extract(
  items: List(item),
  key: fn(item) -> k,
  moving: k,
  prefix: List(item),
) -> Result(#(item, List(item)), Nil) {
  case items {
    [] -> Error(Nil)
    [item, ..rest] ->
      case key(item) == moving {
        True -> Ok(#(item, prepend_reversed(prefix, rest)))
        False -> extract(rest, key, moving, [item, ..prefix])
      }
  }
}

fn insert(
  items: List(item),
  item: item,
  key: fn(item) -> k,
  before: Option(k),
  prefix: List(item),
) -> Result(List(item), Nil) {
  case items, before {
    [], None -> Ok(list.reverse([item, ..prefix]))
    [], Some(_) -> Error(Nil)
    [next, ..rest], _ ->
      case before == Some(key(next)) {
        True -> Ok(prepend_reversed(prefix, [item, ..items]))
        False -> insert(rest, item, key, before, [next, ..prefix])
      }
  }
}

fn prepend_reversed(reversed: List(a), tail: List(a)) -> List(a) {
  case reversed {
    [] -> tail
    [item, ..rest] -> prepend_reversed(rest, [item, ..tail])
  }
}

/// Horizontal drags change width; vertical drags change height.
pub type Axis {
  Horizontal
  Vertical
}

/// Controlled splitter or resize-handle state. Store it in the model across
/// events; a live preview retains the old size so Escape can restore it.
pub opaque type Resize {
  Resize(size: Int, initial: Option(Int))
}

/// Start at the given logical size, idle.
pub fn resize(size: Int) -> Resize {
  Resize(size, None)
}

/// Current size, including any drag preview.
pub fn size(state: Resize) -> Int {
  state.size
}

/// Inclusive limits for the controlled size, in logical pixels.
pub type Limits {
  Limits(min: Int, max: Int)
}

/// A 40px hit target for resizing a neighboring surface. Arrow keys resize
/// by 16px; Home and End reach the configured limits.
pub fn resize_handle(
  id: String,
  label: String,
  axis: Axis,
  state: Resize,
  limits: Limits,
  change: fn(Resize) -> msg,
) -> glui.Node(msg) {
  resize_handle_localized(
    i18n.english(),
    id,
    label,
    axis,
    state,
    limits,
    change,
  )
}

pub fn resize_handle_localized(
  labels: i18n.Labels,
  id: String,
  label: String,
  axis: Axis,
  state: Resize,
  limits: Limits,
  change: fn(Resize) -> msg,
) -> glui.Node(msg) {
  let #(area, grip) = case axis {
    Horizontal -> #([s.w(10), s.min_h(10)], [s.w_px(2), s.h(6)])
    Vertical -> #([s.h(10), s.min_w(10)], [s.w(6), s.h_px(2)])
  }
  let low = int.max(0, limits.min)
  let high = int.max(low, limits.max)
  let bounded = Resize(int.clamp(state.size, low, high), state.initial)
  glui.row([
    glui.row([]) |> glui.style([s.bg_token("accent"), s.rounded_px(2), ..grip]),
  ])
  |> glui.id(id)
  |> glui.role("separator")
  |> glui.label(
    i18n.format(labels.control_value, [
      #("title", label),
      #("value", int.to_string(bounded.size)),
    ]),
  )
  |> glui.tab_index(0)
  |> glui.style([
    s.center(),
    s.items_center(),
    s.rounded_px(8),
    s.hover([s.bg_token("hover")]),
    s.focus_visible([s.ring_token(2, 2, "focus_ring")]),
    ..area
  ])
  |> capture(fn(event) { change(resize_drag(bounded, axis, low, high, event)) })
  |> glui.listen("key_down", False, fn(key) {
    let #(size, handled) = case axis, key {
      Horizontal, "ArrowLeft" | Vertical, "ArrowUp" -> #(
        bounded.size - 16,
        True,
      )
      Horizontal, "ArrowRight" | Vertical, "ArrowDown" -> #(
        bounded.size + 16,
        True,
      )
      _, "Home" -> #(low, True)
      _, "End" -> #(high, True)
      _, _ -> #(state.size, False)
    }
    case handled {
      True -> #(change(Resize(int.clamp(size, low, high), None)), True)
      False -> #(change(state), False)
    }
  })
}

fn resize_drag(
  state: Resize,
  axis: Axis,
  low: Int,
  high: Int,
  event: DragEvent,
) -> Resize {
  let initial = option.unwrap(state.initial, state.size)
  case event {
    Cancelled(_) -> Resize(initial, None)
    Began(drag) | Moved(drag) ->
      Resize(
        int.clamp(initial + along(drag.delta, axis), low, high),
        Some(initial),
      )
    Ended(drag) ->
      Resize(int.clamp(initial + along(drag.delta, axis), low, high), None)
  }
}

fn along(point: Point, axis: Axis) -> Int {
  case axis {
    Horizontal -> point.x
    Vertical -> point.y
  }
}

/// Lay out a sized first pane, a keyboard-accessible splitter, and a growing
/// second pane. Constrain the outer node to the available height for scrolling
/// child panes, and choose limits appropriate to both panes' minimum sizes.
pub fn split_pane(
  id: String,
  label: String,
  axis: Axis,
  state: Resize,
  limits: Limits,
  first: glui.Node(msg),
  second: glui.Node(msg),
  change: fn(Resize) -> msg,
) -> glui.Node(msg) {
  split_pane_localized(
    i18n.english(),
    id,
    label,
    axis,
    state,
    limits,
    first,
    second,
    change,
  )
}

pub fn split_pane_localized(
  labels: i18n.Labels,
  id: String,
  label: String,
  axis: Axis,
  state: Resize,
  limits: Limits,
  first: glui.Node(msg),
  second: glui.Node(msg),
  change: fn(Resize) -> msg,
) -> glui.Node(msg) {
  let low = int.max(0, limits.min)
  let pixels = int.clamp(state.size, low, int.max(low, limits.max))
  let handle =
    resize_handle_localized(labels, id, label, axis, state, limits, change)
  let flexible =
    second |> glui.style([s.grow(), s.basis_px(0), s.min_w(0), s.min_h(0)])
  case axis {
    Horizontal ->
      glui.row([
        first |> glui.style([s.w_px(pixels), s.min_w(0), s.shrink()]),
        handle,
        flexible,
      ])
    Vertical ->
      glui.column([
        first |> glui.style([s.h_px(pixels), s.min_h(0), s.shrink()]),
        handle,
        flexible,
      ])
  }
  |> glui.style([s.stretch(), s.w_percent(100), s.gap(0)])
}

/// A normalized rectangle in source-local logical pixels.
pub type Rect {
  Rect(left: Int, top: Int, width: Int, height: Int)
}

/// Marquee previews retain a rectangle in the coordinate space at press.
pub type MarqueeEvent {
  MarqueePreview(Rect)
  MarqueeSelected(Rect)
  MarqueeCancelled
}

/// Attach box selection to a surface. Draw the rectangle and preview items on
/// MarqueePreview and apply the selection only on MarqueeSelected.
pub fn marquee(
  node: glui.Node(msg),
  change: fn(MarqueeEvent) -> msg,
) -> glui.Node(msg) {
  capture(node, fn(event) {
    change(case event {
      Began(drag) | Moved(drag) -> MarqueePreview(rectangle(drag))
      Ended(drag) -> MarqueeSelected(rectangle(drag))
      Cancelled(_) -> MarqueeCancelled
    })
  })
}

fn rectangle(drag: DragSample) -> Rect {
  let origin = drag.origin
  let delta = drag.delta
  Rect(
    int.min(origin.x, origin.x + delta.x),
    int.min(origin.y, origin.y + delta.y),
    int.absolute_value(delta.x),
    int.absolute_value(delta.y),
  )
}

/// Whether two rectangles have positive overlapping area. Edge contact alone
/// does not select an item.
pub fn intersects(a: Rect, b: Rect) -> Bool {
  int.max(a.left, b.left) < int.min(a.left + a.width, b.left + b.width)
  && int.max(a.top, b.top) < int.min(a.top + a.height, b.top + b.height)
}

/// A pan in progress or a zoom step in percentage points (positive magnifies).
pub type PanZoomEvent {
  Panning(DragEvent)
  Zooming(Int)
}

/// Consume native two-finger pinch zoom when the platform delivers it.
/// The change is in percentage points, positive for magnification.
pub fn pinch_zoom(
  node: glui.Node(msg),
  change: fn(Int) -> msg,
) -> glui.Node(msg) {
  glui.listen(node, "zoom", False, fn(data) {
    let assert Ok(step) = int.parse(data)
    #(change(step), True)
  })
}

/// Viewport transform: apply scale about the content origin, then offset in
/// viewport pixels. Zoom is a percentage in the range 25–400.
pub opaque type PanZoom {
  PanZoom(offset: Point, zoom: Int, initial: Option(Point))
}

/// Start with the content origin at the viewport origin and no magnification.
pub fn viewport() -> PanZoom {
  PanZoom(Point(0, 0), 100, None)
}

/// Current offset in logical pixels and scale in percent.
pub fn transform(state: PanZoom) -> #(Point, Int) {
  #(state.offset, state.zoom)
}

/// Attach captured primary dragging, wheel zoom, and native pinch zoom to a
/// viewport. A positive vertical wheel delta zooms out.
pub fn pan_zoom(
  node: glui.Node(msg),
  change: fn(PanZoomEvent) -> msg,
) -> glui.Node(msg) {
  node
  |> capture(fn(event) { change(Panning(event)) })
  |> wheel(fn(delta) {
    let step = case delta.y {
      0 -> 0
      delta if delta < 0 -> int.max(1, 0 - delta / 4)
      delta -> int.min(-1, 0 - delta / 4)
    }
    change(Zooming(step))
  })
  |> pinch_zoom(fn(step) { change(Zooming(step)) })
}

/// Update a viewport. The given zoom anchor, in viewport-local coordinates,
/// stays over the same content while magnification changes.
pub fn viewport_step(
  state: PanZoom,
  event: PanZoomEvent,
  anchor: Point,
) -> PanZoom {
  let initial = option.unwrap(state.initial, state.offset)
  case event {
    Panning(Began(drag)) | Panning(Moved(drag)) ->
      PanZoom(plus(initial, drag.delta), state.zoom, Some(initial))
    Panning(Ended(drag)) -> PanZoom(plus(initial, drag.delta), state.zoom, None)
    Panning(Cancelled(_)) -> PanZoom(initial, state.zoom, None)
    Zooming(step) -> {
      let zoom = int.clamp(state.zoom + int.clamp(step, -375, 375), 25, 400)
      let offset =
        Point(
          anchor.x + { state.offset.x - anchor.x } * zoom / state.zoom,
          anchor.y + { state.offset.y - anchor.y } * zoom / state.zoom,
        )
      let shift = Point(offset.x - state.offset.x, offset.y - state.offset.y)
      PanZoom(
        offset,
        zoom,
        option.map(state.initial, fn(base) { plus(base, shift) }),
      )
    }
  }
}

fn plus(a: Point, b: Point) -> Point {
  Point(a.x + b.x, a.y + b.y)
}
