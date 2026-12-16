import design/art
import design/chart
import gleam/float
import gleam/int
import gleam/list
import gleam/option.{type Option, None, Some}
import glui
import glui/canvas
import glui/effect
import glui/gestures
import glui/motion
import glui/style as s
import glui/subscription
import glui_shadcn/badge
import glui_shadcn/button
import glui_shadcn/label
import glui_shadcn/layout
import glui_shadcn/separator
import glui_shadcn/switch
import glui_shadcn/typography
import lui_theme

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
    None -> 0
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
pub fn view(model: Model) -> glui.Node(Msg) {
  layout.column([
    heading(model),
    layout.row([artboard(model), analytics(model.plot)])
      |> glui.style([s.gap(3), s.items_center(), s.start()])
      |> glui.style([
        s.w_percent(100),
        s.items_start(),
        s.gap(5),
        s.at_max_width(870, [s.flex_column(), s.stretch()]),
      ]),
  ])
  |> glui.style([s.gap(3), s.stretch(), s.start()])
  |> glui.role("main")
  |> glui.style([
    s.bg_token("surface"),
    s.text_token("text"),
    s.w_percent(100),
    s.h_percent(100),
    s.px(8),
    s.py(6),
    s.gap(5),
    s.scroll(),
    s.at_max_width(870, [s.px(4), s.py(4)]),
  ])
  |> lui_theme.dark()
}

fn heading(model: Model) -> glui.Node(Msg) {
  layout.row([
    layout.column([
      typography.heading(1, "设计工作台"),
      muted("编辑潮汐海报的画板，并查看示例修订数据。"),
    ])
      |> glui.style([s.gap(3), s.stretch(), s.start()])
      |> glui.style([s.gap(1), s.min_w(0)]),
    switch.switch(
      "motion-reduced",
      "减少动态",
      model.system_reduced || model.local_reduced,
      model.system_reduced,
      Reduced,
    ),
  ])
  |> glui.style([s.gap(3), s.items_center(), s.start()])
  |> glui.style([s.between(), s.wrap(), s.gap(3)])
}

fn artboard(model: Model) -> glui.Node(Msg) {
  let Camera(x_track, y_track, zoom_track) = model.camera
  let x = motion.value(x_track)
  let y = motion.value(y_track)
  let scale = motion.value(zoom_track)
  let portrait = motion.target(model.proportions) == 1.0
  layout.section([
    layout.row([
      typography.heading(2, "潮汐海报"),
      badge.badge_with(badge.Secondary, "矢量画板", badge.styles()),
    ])
      |> glui.style([s.gap(3), s.items_center(), s.start()])
      |> glui.style([s.between(), s.wrap()]),
    layout.row([
      choice("layout-landscape", "横向", !portrait, Portrait(False)),
      choice("layout-portrait", "纵向", portrait, Portrait(True)),
      switch.switch(
        "art-guides",
        "辅助线",
        motion.target(model.guides) == 1.0,
        False,
        Guides,
      ),
    ])
      |> glui.style([s.gap(3), s.items_center(), s.start()])
      |> glui.style([s.wrap(), s.gap(2)]),
    glui.column([])
      |> canvas.draw(
        canvas.Centered,
        art.drawings(x, y, scale /. 100.0, model.proportions, model.guides),
      )
      |> glui.id("poster-canvas")
      |> glui.attr("cursor", "grab")
      |> glui.role("region")
      |> glui.label("潮汐海报画板，方向键移动，+ 和 - 缩放，Home 重置")
      |> glui.tab_index(0)
      |> gestures.capture(Drag)
      |> gestures.wheel(Wheel)
      |> gestures.pinch_zoom(Zoom)
      |> glui.listen("key_down", False, canvas_key)
      |> glui.style([
        s.w_percent(100),
        s.h_px(294),
        s.bg_token("sunken"),
        s.border_px_token(1, "border_subtle"),
        s.rounded_px(8),
        s.corners_continuous(),
      ]),
    layout.row([
      button.secondary("缩小", Zoom(-10))
        |> glui.id("zoom-out")
        |> glui.role("button")
        |> glui.label("缩小")
        |> glui.tab_index(0)
        |> glui.disabled(scale <=. 50.0),
      label.label(int.to_string(float.round(scale)) <> "%")
        |> glui.style([s.w_px(46), s.align_center(), s.tabular_nums()]),
      button.secondary("放大", Zoom(10))
        |> glui.id("zoom-in")
        |> glui.role("button")
        |> glui.label("放大")
        |> glui.tab_index(0)
        |> glui.disabled(scale >=. 200.0),
      button.ghost("重置视图", Reset)
        |> glui.id("zoom-reset")
        |> glui.role("button")
        |> glui.label("重置视图")
        |> glui.tab_index(0),
    ])
      |> glui.style([s.gap(3), s.items_center(), s.start()])
      |> glui.style([s.wrap(), s.gap(2)]),
    muted(
      "偏移 "
      <> int.to_string(float.round(x))
      <> ", "
      <> int.to_string(float.round(y)),
    )
      |> glui.style([s.tabular_nums()]),
    muted("拖动画板，或用方向键移动。滚轮缩放。"),
  ])
  |> glui.style([
    s.gap(3),
    s.stretch(),
    s.start(),
    s.p(5),
    s.rounded_px(12),
    s.bg_token("panel"),
    s.border_px_token(1, "border_subtle"),
  ])
  |> glui.style([
    s.w_percent(55),
    s.min_w(0),
    s.shrink(),
    s.rounded_px(8),
    s.corners_continuous(),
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

fn analytics(plot: Plot) -> glui.Node(Msg) {
  let counts = chart.counts(plot.period)
  let total = list.fold(counts, 0, fn(total, count) { total + count })
  let peak = list.fold(counts, 0, int.max)
  let marked = motion.target(plot.marker) == 1.0
  layout.section([
    layout.row([
      typography.heading(2, "修订趋势"),
      badge.badge_with(badge.Secondary, "示例数据", badge.styles()),
    ])
      |> glui.style([s.gap(3), s.items_center(), s.start()])
      |> glui.style([s.between(), s.wrap()]),
    muted("逐日修订 · 纵轴范围为 0–100 次"),
    layout.row([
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
      |> glui.style([s.gap(3), s.items_center(), s.start()])
      |> glui.style([s.gap(2)]),
    glui.column([])
      |> canvas.draw(
        canvas.Stretch(360.0, 160.0),
        chart.drawings(
          chart.sample(plot.from, plot.period, plot.blend),
          plot.marker,
          plot.pulse,
        ),
      )
      |> glui.role("image")
      |> glui.label("修订次数折线图，逐日数据见下方")
      |> glui.style([
        s.w_percent(100),
        s.h_px(160),
        s.rounded_px(8),
        s.corners_continuous(),
        s.bg(lui_theme.code_bg),
        s.border_px_token(1, "border_subtle"),
      ]),
    layout.grid(
      6,
      list.map(list.zip(["周一", "周二", "周三", "周四", "周五", "周六"], counts), fn(day) {
        layout.column([
          muted(day.0) |> glui.style([s.text_px(12), s.align_center()]),
          label.label(int.to_string(day.1))
            |> glui.style([s.align_center(), s.tabular_nums()]),
        ])
        |> glui.style([s.gap(3), s.stretch(), s.start()])
        |> glui.label(day.0 <> " " <> int.to_string(day.1) <> " 次")
        |> glui.style([s.gap(1)])
      }),
    )
      |> glui.style([s.stretch(), s.start(), s.w_percent(100)])
      |> glui.style([s.gap(1)]),
    separator.separator(),
    layout.row([
      label.label("合计 " <> int.to_string(total) <> " 次")
        |> glui.style([s.tabular_nums()]),
      button.secondary(
        case marked {
          True -> "隐藏峰值"
          False -> "标出峰值"
        },
        MarkPeak,
      )
        |> glui.id("chart-mark-peak")
        |> glui.role("button")
        |> glui.label(case marked {
          True -> "隐藏峰值"
          False -> "标出峰值"
        })
        |> glui.tab_index(0),
    ])
      |> glui.style([s.gap(3), s.items_center(), s.start()])
      |> glui.style([s.between(), s.wrap(), s.gap(2)]),
    muted(case marked {
      True -> "单日峰值 " <> int.to_string(peak) <> " 次"
      False -> "选择不同周次比较逐日趋势。"
    }),
    muted(case motion.active(plot.blend) {
      True -> "趋势更新中"
      False -> "趋势已更新"
    }),
  ])
  |> glui.style([
    s.gap(3),
    s.stretch(),
    s.start(),
    s.p(5),
    s.rounded_px(12),
    s.bg_token("panel"),
    s.border_px_token(1, "border_subtle"),
  ])
  |> glui.style([
    s.w_percent(45),
    s.min_w(0),
    s.shrink(),
    s.rounded_px(8),
    s.corners_continuous(),
    s.at_max_width(870, [s.w_percent(100)]),
  ])
}

fn choice(
  id: String,
  title: String,
  selected: Bool,
  message: Msg,
) -> glui.Node(Msg) {
  {
    case selected {
      True -> button.button
      False -> button.secondary
    }
  }(title, message)
  |> glui.id(id)
  |> glui.role("button")
  |> glui.label(title)
  |> glui.tab_index(0)
  |> glui.selected(selected)
}

fn muted(text: String) -> glui.Node(msg) {
  typography.text(text)
  |> glui.style([s.text_px(14), s.text_token("muted"), s.text_wrap()])
}
