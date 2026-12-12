import design/art
import design/chart
import effect
import gleam/float
import gleam/int
import gleam/list
import gleam/option.{type Option, None, Some}
import lusx
import lusx/style as s
import lusx/theme
import subscription
import ui
import ui/canvas
import ui/components as c
import ui/gestures
import ui/motion

/// Default window for the vector design workbench.
pub const window = #("设计工作台 · 潮汐海报", 1120, 748)

const camera_spring = motion.Spring(380)

const layout_tween = motion.Tween(240, motion.EaseInOut)

/// Application state with independent tracks for the canvas and plot.
pub opaque type Model {
  Model(
    camera: Camera,
    drag_origin: Option(#(Float, Float)),
    proportions: motion.Track,
    guides: motion.Track,
    plot: Plot,
    system_reduced: Bool,
    local_reduced: Bool,
    last_tick: Option(Int),
  )
}

type Camera {
  Camera(x: motion.Track, y: motion.Track, zoom: motion.Track)
}

type Plot {
  Plot(
    period: chart.Period,
    from: List(Float),
    blend: motion.Track,
    marker: motion.Track,
    pulse: motion.Track,
  )
}

/// Actions available to pointer, keyboard, and host subscriptions.
pub type Msg {
  Drag(gestures.DragEvent)
  Pan(Int, Int)
  Wheel(gestures.Point)
  Zoom(Int)
  Reset
  Portrait(Bool)
  Guides(Bool)
  SelectPeriod(chart.Period)
  MarkPeak
  Reduced(Bool)
  SystemReduced(Bool)
  Tick(Int)
  Ignore
}

/// Open the workbench with the original poster and current chart data settled.
pub fn init() -> #(Model, effect.Effect(Msg)) {
  let zero = motion.still(0.0)
  #(
    Model(
      Camera(zero, zero, motion.still(100.0)),
      None,
      zero,
      zero,
      Plot(chart.ThisWeek, [], motion.still(1.0), zero, zero),
      False,
      False,
      None,
    ),
    effect.none(),
  )
}

/// Listen for platform motion preferences and sample only active animations.
pub fn subscriptions(model: Model) -> subscription.Subscription(Msg) {
  subscription.batch([
    motion.preference(SystemReduced),
    motion.ticks(animating(model), Tick),
  ])
}

/// Apply an edit or sample all running tracks at the same elapsed time.
pub fn update(model: Model, message: Msg) -> #(Model, effect.Effect(Msg)) {
  let reduced = model.system_reduced || model.local_reduced
  let next = case message {
    Drag(event) -> drag(model, event)
    Pan(x, y) -> {
      let camera = model.camera
      let next =
        pan(camera, motion.value(camera.x), motion.value(camera.y), x, y)
      Model(..model, camera: next, drag_origin: None)
    }
    Wheel(sample) -> {
      let step = int.clamp(0 - sample.y / 6, -25, 25)
      // Fine wheel deltas still move one percentage point instead of being lost.
      case step, sample.y {
        0, dy if dy > 0 -> zoom(model, -1)
        0, dy if dy < 0 -> zoom(model, 1)
        _, _ -> zoom(model, step)
      }
    }
    Zoom(amount) -> zoom(model, amount)
    Reset -> {
      let camera = model.camera
      Model(
        ..model,
        drag_origin: None,
        camera: Camera(
          motion.retarget(camera.x, 0.0, camera_spring, reduced),
          motion.retarget(camera.y, 0.0, camera_spring, reduced),
          motion.retarget(camera.zoom, 100.0, camera_spring, reduced),
        ),
      )
    }
    Portrait(portrait) -> {
      let to = case portrait {
        True -> 1.0
        False -> 0.0
      }
      Model(
        ..model,
        proportions: motion.retarget(
          model.proportions,
          to,
          layout_tween,
          reduced,
        ),
      )
    }
    Guides(visible) ->
      Model(..model, guides: motion.reveal(model.guides, visible, reduced))
    SelectPeriod(period) ->
      Model(..model, plot: select_period(model.plot, period, reduced))
    MarkPeak -> Model(..model, plot: mark_peak(model.plot, reduced))
    Reduced(value) -> with_preference(Model(..model, local_reduced: value))
    SystemReduced(value) ->
      with_preference(Model(..model, system_reduced: value))
    Tick(time) -> tick(model, time)
    Ignore -> model
  }
  #(next, effect.none())
}

fn animating(model: Model) -> Bool {
  let Camera(x, y, zoom) = model.camera
  let Plot(_, _, blend, marker, pulse) = model.plot
  motion.active(x)
  || motion.active(y)
  || motion.active(zoom)
  || motion.active(model.proportions)
  || motion.active(model.guides)
  || motion.active(blend)
  || motion.active(marker)
  || motion.active(pulse)
}

fn with_preference(model: Model) -> Model {
  case model.system_reduced || model.local_reduced {
    False -> model
    True -> map_tracks(model, motion.finish)
  }
}

fn tick(model: Model, now: Int) -> Model {
  let delta = case model.last_tick {
    None -> 16
    Some(previous) -> int.max(now - previous, 0)
  }
  let sampled = map_tracks(model, fn(track) { motion.advance(track, delta) })
  case animating(sampled) {
    True -> Model(..sampled, last_tick: Some(now))
    False -> sampled
  }
}

fn map_tracks(model: Model, map: fn(motion.Track) -> motion.Track) -> Model {
  let Camera(x, y, zoom) = model.camera
  let plot = model.plot
  Model(
    ..model,
    camera: Camera(map(x), map(y), map(zoom)),
    proportions: map(model.proportions),
    guides: map(model.guides),
    plot: Plot(
      ..plot,
      blend: map(plot.blend),
      marker: map(plot.marker),
      pulse: map(plot.pulse),
    ),
    last_tick: None,
  )
}

fn drag(model: Model, event: gestures.DragEvent) -> Model {
  let camera = model.camera
  case event {
    gestures.Began(_) -> {
      let x = motion.value(camera.x)
      let y = motion.value(camera.y)
      Model(
        ..model,
        camera: Camera(..camera, x: motion.still(x), y: motion.still(y)),
        drag_origin: Some(#(x, y)),
      )
    }
    gestures.Moved(sample) -> move_drag(model, sample.delta)
    gestures.Ended(sample) -> {
      let moved = move_drag(model, sample.delta)
      Model(..moved, drag_origin: None)
    }
    gestures.Cancelled(_) ->
      case model.drag_origin {
        None -> model
        Some(#(x, y)) ->
          Model(
            ..model,
            camera: Camera(..camera, x: motion.still(x), y: motion.still(y)),
            drag_origin: None,
          )
      }
  }
}

fn move_drag(model: Model, delta: gestures.Point) -> Model {
  case model.drag_origin {
    None -> model
    Some(#(x, y)) ->
      Model(..model, camera: pan(model.camera, x, y, delta.x, delta.y))
  }
}

fn pan(camera: Camera, x: Float, y: Float, dx: Int, dy: Int) -> Camera {
  Camera(
    ..camera,
    x: motion.still(float.clamp(x +. int.to_float(dx), -420.0, 420.0)),
    y: motion.still(float.clamp(y +. int.to_float(dy), -220.0, 220.0)),
  )
}

fn zoom(model: Model, amount: Int) -> Model {
  let camera = model.camera
  case amount == 0 {
    True -> model
    False -> {
      let next =
        float.clamp(
          motion.value(camera.zoom) +. int.to_float(amount),
          50.0,
          200.0,
        )
      Model(..model, camera: Camera(..camera, zoom: motion.still(next)))
    }
  }
}

fn select_period(plot: Plot, period: chart.Period, reduced: Bool) -> Plot {
  case plot.period == period {
    True -> plot
    False -> {
      let from = chart.sample(plot.from, plot.period, plot.blend)
      Plot(
        ..plot,
        period: period,
        from: from,
        blend: motion.retarget(
          motion.still(0.0),
          1.0,
          motion.Tween(300, motion.EaseInOut),
          reduced,
        ),
      )
    }
  }
}

fn mark_peak(plot: Plot, reduced: Bool) -> Plot {
  let show = motion.target(plot.marker) == 0.0
  let pulse = case show {
    False -> motion.still(0.0)
    True ->
      motion.keyframes(
        plot.pulse,
        [
          motion.Frame(85, 1.0, motion.EaseOut),
          motion.Frame(190, 0.0, motion.EaseInOut),
        ],
        reduced,
      )
  }
  Plot(..plot, marker: motion.reveal(plot.marker, show, reduced), pulse: pulse)
}

/// Compose a responsive, keyboard-accessible artboard and its live chart.
pub fn view(model: Model) -> ui.Node(Msg) {
  c.column([
    heading(model),
    c.row([artboard(model), analytics(model.plot)])
      |> lusx.inline([
        s.w_percent(100),
        s.items_start(),
        s.gap(5),
        s.at_max_width(870, [s.flex_column(), s.stretch()]),
      ]),
  ])
  |> ui.role("main")
  |> lusx.inline([
    theme.light(),
    theme.token("accent", 0x235c50),
    theme.token("surface", 0xf2f4ef),
    theme.token("border", 0xd3ded6),
    theme.token("muted", 0x50665d),
    theme.token("selection", 0xe1ede5),
    s.bg_token("surface"),
    s.w_percent(100),
    s.h_percent(100),
    s.px(8),
    s.py(6),
    s.gap(5),
    s.scroll(),
    s.at_max_width(870, [s.px(4), s.py(4)]),
  ])
}

fn heading(model: Model) -> ui.Node(Msg) {
  c.row([
    c.column([c.heading("设计工作台", 1), muted("编辑潮汐海报的画板，并查看示例修订数据。")])
      |> lusx.inline([s.gap(1), s.min_w(0)]),
    c.switch(
      "motion-reduced",
      "减少动态",
      model.system_reduced || model.local_reduced,
      model.system_reduced,
      Reduced,
    ),
  ])
  |> lusx.inline([s.between(), s.wrap(), s.gap(3)])
}

fn artboard(model: Model) -> ui.Node(Msg) {
  let Camera(x_track, y_track, zoom_track) = model.camera
  let x = motion.value(x_track)
  let y = motion.value(y_track)
  let scale = motion.value(zoom_track)
  let portrait = motion.target(model.proportions) == 1.0
  c.card([
    c.row([c.heading("潮汐海报", 2), c.badge("矢量画板", c.Neutral)])
      |> lusx.inline([s.between(), s.wrap()]),
    c.row([
      choice("layout-landscape", "横向", !portrait, Portrait(False)),
      choice("layout-portrait", "纵向", portrait, Portrait(True)),
      c.switch(
        "art-guides",
        "辅助线",
        motion.target(model.guides) == 1.0,
        False,
        Guides,
      ),
    ])
      |> lusx.inline([s.wrap(), s.gap(2)]),
    ui.column([])
      |> canvas.draw(
        canvas.Centered,
        art.drawings(x, y, scale /. 100.0, model.proportions, model.guides),
      )
      |> ui.id("poster-canvas")
      |> ui.role("region")
      |> ui.label("潮汐海报画板，方向键移动，+ 和 - 缩放，Home 重置")
      |> ui.tab_index(0)
      |> gestures.capture(Drag)
      |> gestures.wheel(Wheel)
      |> gestures.pinch_zoom(Zoom)
      |> ui.listen("key_down", False, canvas_key)
      |> lusx.inline([
        s.w_percent(100),
        s.h_px(294),
        s.bg(0xeef3ed),
        s.border(1, 0xd1e0d5),
        s.rounded_px(10),
      ]),
    c.row([
      c.button("zoom-out", "缩小", c.Secondary, scale <=. 50.0, Zoom(-10)),
      c.label(int.to_string(float.round(scale)) <> "%")
        |> lusx.inline([s.w_px(46), s.align_center()]),
      c.button("zoom-in", "放大", c.Secondary, scale >=. 200.0, Zoom(10)),
      c.button("zoom-reset", "重置视图", c.Quiet, False, Reset),
    ])
      |> lusx.inline([s.wrap(), s.gap(2)]),
    muted(
      "偏移 "
      <> int.to_string(float.round(x))
      <> ", "
      <> int.to_string(float.round(y)),
    ),
    muted("拖动画板，或用方向键移动。滚轮缩放。"),
  ])
  |> lusx.inline([
    s.w_percent(55),
    s.min_w(0),
    s.shrink(),
    s.at_max_width(870, [s.w_percent(100)]),
  ])
}

fn canvas_key(key: String) -> #(Msg, Bool) {
  case key {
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

fn analytics(plot: Plot) -> ui.Node(Msg) {
  let counts = chart.counts(plot.period)
  let total = list.fold(counts, 0, fn(total, count) { total + count })
  let peak = list.fold(counts, 0, int.max)
  let marked = motion.target(plot.marker) == 1.0
  c.card([
    c.row([c.heading("修订趋势", 2), c.badge("示例数据", c.Neutral)])
      |> lusx.inline([s.between(), s.wrap()]),
    muted("逐日修订 · 纵轴范围为 0–100 次"),
    c.row([
      choice(
        "chart-this-week",
        "本周",
        plot.period == chart.ThisWeek,
        SelectPeriod(chart.ThisWeek),
      ),
      choice(
        "chart-last-week",
        "上周",
        plot.period == chart.LastWeek,
        SelectPeriod(chart.LastWeek),
      ),
    ])
      |> lusx.inline([s.gap(2)]),
    ui.column([])
      |> canvas.draw(
        canvas.Stretch(360.0, 160.0),
        chart.drawings(
          chart.sample(plot.from, plot.period, plot.blend),
          plot.marker,
          plot.pulse,
        ),
      )
      |> ui.role("image")
      |> ui.label("修订次数折线图，逐日数据见下方")
      |> lusx.inline([
        s.w_percent(100),
        s.h_px(160),
        s.rounded_px(8),
        s.bg(0xf4f8f4),
      ]),
    c.grid(
      6,
      list.map(list.zip(["周一", "周二", "周三", "周四", "周五", "周六"], counts), fn(day) {
        c.column([
          muted(day.0) |> lusx.inline([s.text_px(12), s.align_center()]),
          c.label(int.to_string(day.1)) |> lusx.inline([s.align_center()]),
        ])
        |> ui.label(day.0 <> " " <> int.to_string(day.1) <> " 次")
        |> lusx.inline([s.gap(1)])
      }),
    )
      |> lusx.inline([s.gap(1)]),
    c.divider(),
    c.row([
      c.label("合计 " <> int.to_string(total) <> " 次"),
      c.button(
        "chart-mark-peak",
        case marked {
          True -> "隐藏峰值"
          False -> "标出峰值"
        },
        c.Secondary,
        False,
        MarkPeak,
      ),
    ])
      |> lusx.inline([s.between(), s.wrap(), s.gap(2)]),
    muted(case marked {
      True -> "单日峰值 " <> int.to_string(peak) <> " 次"
      False -> "选择不同周次比较逐日趋势。"
    }),
    muted(case motion.active(plot.blend) {
      True -> "趋势更新中"
      False -> "趋势已更新"
    }),
  ])
  |> lusx.inline([
    s.w_percent(45),
    s.min_w(0),
    s.shrink(),
    s.at_max_width(870, [s.w_percent(100)]),
  ])
}

fn choice(
  id: String,
  title: String,
  selected: Bool,
  message: Msg,
) -> ui.Node(Msg) {
  c.button(
    id,
    title,
    case selected {
      True -> c.Primary
      False -> c.Secondary
    },
    False,
    message,
  )
  |> ui.selected(selected)
}

fn muted(text: String) -> ui.Node(msg) {
  c.text(text)
  |> lusx.inline([s.text_px(14), s.text_token("muted"), s.text_wrap()])
}
