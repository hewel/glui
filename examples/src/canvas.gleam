import gleam/int
import gleam/list
import gleam/option.{type Option, None, Some}
import glui
import glui/canvas as c
import glui/gestures
import glui/headless/collection
import glui/headless/slider as range
import glui/motion
import glui/style as s
import glui/subscription
import glui_shadcn/badge
import glui_shadcn/button
import glui_shadcn/card
import glui_shadcn/layout
import glui_shadcn/separator
import glui_shadcn/slider
import glui_shadcn/switch
import glui_shadcn/tabs
import glui_shadcn/theme
import glui_shadcn/tokens as t
import glui_shadcn/typography

pub const window = #("Glui · Canvas", 1080, 720)

pub type Preset {
  Rise
  Wave
  Peak
}

pub opaque type Model {
  Model(
    preset: Preset,
    bars: List(motion.Track),
    curve: String,
    last_tick: Option(Int),
    reduced: Bool,
    system_reduced: Bool,
    radius: Int,
    x: Int,
    y: Int,
    zoom: Int,
    origin: Option(gestures.Point),
  )
}

pub type Msg {
  Select(Preset)
  Curve(String)
  Reduced(Bool)
  SystemReduced(Bool)
  Tick(Int)
  Radius(Int)
  Drag(gestures.DragEvent)
  Wheel(gestures.Point)
  Zoom(Int)
  Pan(Int, Int)
  Reset
  Ignore
}

fn heights(preset: Preset) -> List(Float) {
  case preset {
    Rise -> [48.0, 72.0, 96.0, 120.0, 144.0, 168.0, 192.0, 216.0, 240.0]
    Wave -> [96.0, 192.0, 240.0, 144.0, 72.0, 120.0, 216.0, 168.0, 96.0]
    Peak -> [48.0, 72.0, 120.0, 192.0, 264.0, 192.0, 120.0, 72.0, 48.0]
  }
}

pub fn init() -> Model {
  Model(
    Wave,
    list.map(heights(Wave), motion.still),
    "spring",
    None,
    False,
    False,
    12,
    0,
    0,
    100,
    None,
  )
}

fn moving(bars: List(motion.Track)) -> Bool {
  list.any(bars, motion.active)
}

pub fn subscriptions(model: Model) -> subscription.Subscription(Msg) {
  subscription.batch([
    motion.preference(SystemReduced),
    motion.ticks(moving(model.bars), Tick),
  ])
}

fn preference(model: Model) -> Model {
  case model.reduced || model.system_reduced {
    True ->
      Model(..model, bars: list.map(model.bars, motion.finish), last_tick: None)
    False -> model
  }
}

fn select(model: Model, preset: Preset) -> Model {
  let transition = case model.curve {
    "spring" -> motion.Spring(420)
    _ -> motion.Tween(480, motion.EaseInOut)
  }
  let reduced = model.reduced || model.system_reduced
  let bars =
    list.map(list.zip(model.bars, heights(preset)), fn(pair) {
      motion.retarget(pair.0, pair.1, transition, reduced)
    })
  Model(..model, preset: preset, bars: bars, last_tick: None)
}

pub fn update(model: Model, msg: Msg) -> Model {
  case msg {
    Select(preset) -> select(model, preset)
    Curve(curve) -> select(Model(..model, curve: curve), model.preset)
    Reduced(value) -> preference(Model(..model, reduced: value))
    SystemReduced(value) -> preference(Model(..model, system_reduced: value))
    Tick(now) -> {
      let delta = case model.last_tick {
        None -> 0
        Some(previous) -> int.max(0, now - previous)
      }
      let bars = list.map(model.bars, motion.advance(_, delta))
      let last = case moving(bars) {
        True -> Some(now)
        False -> None
      }
      Model(..model, bars: bars, last_tick: last)
    }
    Radius(value) -> Model(..model, radius: value)
    Drag(gestures.Began(_)) ->
      Model(..model, origin: Some(gestures.Point(model.x, model.y)))
    Drag(gestures.Moved(sample)) -> drag(model, sample.delta)
    Drag(gestures.Ended(sample)) ->
      Model(..drag(model, sample.delta), origin: None)
    Drag(gestures.Cancelled(_)) ->
      Model(..drag(model, gestures.Point(0, 0)), origin: None)
    Wheel(point) -> {
      let step = case point.y {
        0 -> 0
        y if y < 0 -> int.clamp(0 - y / 6, 1, 25)
        y -> 0 - int.clamp(y / 6, 1, 25)
      }
      zoom(model, step)
    }
    Zoom(step) -> zoom(model, step)
    Pan(dx, dy) -> pan(model, model.x + dx, model.y + dy)
    Reset -> Model(..model, x: 0, y: 0, zoom: 100, origin: None)
    Ignore -> model
  }
}

fn zoom(model: Model, step: Int) -> Model {
  Model(..model, zoom: int.clamp(model.zoom + step, 50, 200))
}

fn pan(model: Model, x: Int, y: Int) -> Model {
  Model(..model, x: int.clamp(x, -360, 360), y: int.clamp(y, -240, 240))
}

fn drag(model: Model, delta: gestures.Point) -> Model {
  case model.origin {
    None -> model
    Some(origin) -> pan(model, origin.x + delta.x, origin.y + delta.y)
  }
}

fn key(value: String) -> #(Msg, Bool) {
  case value {
    "ArrowLeft" -> #(Pan(-12, 0), True)
    "ArrowRight" -> #(Pan(12, 0), True)
    "ArrowUp" -> #(Pan(0, -12), True)
    "ArrowDown" -> #(Pan(0, 12), True)
    "+" | "=" -> #(Zoom(10), True)
    "-" -> #(Zoom(-10), True)
    "Home" -> #(Reset, True)
    _ -> #(Ignore, False)
  }
}

fn grid(step: Int, segments: List(c.Segment)) -> List(c.Segment) {
  case step {
    33 -> segments
    _ -> {
      let at = int.to_float(step * 24)
      grid(step + 1, [
        c.MoveTo(c.Point(at, -768.0)),
        c.LineTo(c.Point(at, 768.0)),
        c.MoveTo(c.Point(-768.0, at)),
        c.LineTo(c.Point(768.0, at)),
        ..segments
      ])
    }
  }
}

fn drawing(model: Model) -> List(c.Drawing) {
  let scale = int.to_float(model.zoom) /. 100.0
  let bars =
    list.index_map(model.bars, fn(track, index) {
      let x = int.to_float({ index - 4 } * 48)
      let height = motion.value(track)
      let ink = case index == 4 {
        True -> 0xffbc70
        False -> 0x65dfc1
      }
      c.fill(
        c.rect(x -. 16.0, 120.0 -. height, 32.0, height),
        c.NonZero,
        c.Solid(c.rgb(ink)),
      )
    })
  let guides = c.path(c.Point(-768.0, -768.0), grid(-32, []))
  [
    c.stroke(
      guides,
      c.StrokeStyle(1.0, c.ButtCap, c.BevelJoin),
      c.Solid(c.rgb(0x242b30)),
    ),
    c.transform(
      c.Transform(
        scale,
        0.0,
        0.0,
        scale,
        int.to_float(model.x),
        int.to_float(model.y),
      ),
      [
        c.fill(
          c.rect(-240.0, 120.0, 480.0, 1.5),
          c.NonZero,
          c.Solid(c.rgb(0x849299)),
        ),
        ..bars
      ],
    ),
  ]
}

pub fn view(model: Model) -> glui.Node(Msg) {
  layout.column([
    layout.row([
      typography.heading(1, "Vector canvas") |> glui.style([s.text_px(24)]),
      badge.badge_with(
        badge.Secondary,
        case moving(model.bars) {
          True -> "Animating"
          False -> "At rest"
        },
        badge.styles(),
      ),
      layout.spacer(),
      button.secondary("Zoom out", Zoom(-10))
        |> glui.id("canvas-out")
        |> glui.disabled(model.zoom == 50),
      typography.small(int.to_string(model.zoom) <> "%")
        |> glui.style([s.tabular_nums(), s.w_px(48), s.align_center()]),
      button.secondary("Zoom in", Zoom(10))
        |> glui.id("canvas-in")
        |> glui.disabled(model.zoom == 200),
      button.outline("Reset view", Reset) |> glui.id("canvas-reset"),
    ])
      |> glui.style([s.wrap(), s.gap(3)]),
    glui.row([
      layout.column([
        glui.column([])
          |> c.draw(c.Centered, drawing(model))
          |> glui.id("canvas-board")
          |> glui.role("region")
          |> glui.label(
            "Bar chart. Arrow keys pan, plus and minus zoom, Home resets the view.",
          )
          |> glui.attr("cursor", "grab")
          |> glui.tab_index(0)
          |> gestures.capture(Drag)
          |> gestures.wheel(Wheel)
          |> gestures.pinch_zoom(Zoom)
          |> glui.listen("key_down", False, key)
          |> glui.style([
            s.w_percent(100),
            s.h_px(480),
            s.grow(),
            s.bg(0x11171b),
            s.rounded_px(12),
            s.corners_continuous(),
            t.focus_visible(),
          ]),
        layout.row([
          typography.muted("Drag to pan. Scroll to zoom."),
          typography.small(
            "Offset: "
            <> int.to_string(model.x)
            <> ", "
            <> int.to_string(model.y),
          )
            |> glui.style([s.tabular_nums()]),
        ])
          |> glui.style([s.between(), s.wrap()]),
      ])
        |> glui.style([s.grow(), s.shrink(), s.min_w(0), s.gap(3)]),
      inspector(model),
    ])
      |> glui.style([
        s.grow(),
        s.gap(5),
        s.stretch(),
        s.at_max_width(860, [s.flex_column()]),
      ]),
  ])
  |> glui.style([
    s.w_percent(100),
    s.h_percent(100),
    s.scroll(),
    s.p(6),
    s.gap(5),
    t.bg(t.Background),
    t.text(t.Foreground),
    theme.dark(),
  ])
  |> glui.style(theme.apply_palette(theme.neutral_dark()))
}

fn preset(
  label: String,
  id: String,
  value: Preset,
  current: Preset,
) -> glui.Node(Msg) {
  button.outline(label, Select(value))
  |> glui.id(id)
  |> glui.selected(value == current)
  |> glui.style([
    s.grow(),
    s.selected([t.bg(t.Primary), t.text(t.PrimaryForeground)]),
  ])
}

fn inspector(model: Model) -> glui.Node(Msg) {
  let items = [
    collection.Item("spring", "Spring", False),
    collection.Item("tween", "Tween", False),
  ]
  let parts =
    tabs.connect(
      "curve",
      items,
      Some(model.curve),
      glui.Horizontal,
      False,
      True,
      Curve,
    )
  card.card([
    typography.heading(2, "Motion"),
    tabs.list(parts, list.map(items, tabs.trigger(parts, _))),
    tabs.panel(parts, model.curve, [
      typography.muted(case model.curve {
        "spring" -> "Spring follows the new target with momentum."
        _ -> "Tween eases into place in 480 ms."
      }),
    ]),
    typography.small("Bar preset"),
    layout.row([
      preset("Rise", "canvas-rise", Rise, model.preset),
      preset("Wave", "canvas-wave", Wave, model.preset),
      preset("Peak", "canvas-peak", Peak, model.preset),
    ])
      |> glui.style([s.gap(2)]),
    switch.switch(
      "canvas-reduced",
      "Reduce motion",
      model.system_reduced || model.reduced,
      model.system_reduced,
      Reduced,
    ),
    separator.separator(),
    layout.row([
      typography.small("Corner radius"),
      typography.small(int.to_string(model.radius) <> " px")
        |> glui.style([s.tabular_nums()]),
    ])
      |> glui.style([s.between()]),
    slider.slider(
      "canvas-radius",
      "Corner radius",
      range.range(0, 36, 1),
      model.radius,
      244,
      False,
      Radius,
    ),
    layout.row([
      sample("Round", model.radius, s.corners_round()),
      sample("Continuous", model.radius, s.corners_continuous()),
    ])
      |> glui.style([s.gap(3), s.between()]),
  ])
  |> glui.style([
    s.w_px(304),
    s.gap(4),
    s.rounded_px(12),
    s.at_max_width(860, [s.w_percent(100)]),
  ])
}

fn sample(title: String, radius: Int, style: s.Style) -> glui.Node(Msg) {
  layout.column([
    glui.column([])
      |> glui.style([
        s.w_px(100),
        s.h_px(80),
        s.bg(0x65dfc1),
        s.rounded_px(radius),
        style,
      ]),
    typography.muted(title),
  ])
  |> glui.style([s.items_center(), s.gap(2)])
}
