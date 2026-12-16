import glui
import glui/headless/dialog as h_dialog
import glui/headless/popover as h_popover
import glui/headless/presence
import glui/motion as m
import glui/style as s
import glui_shadcn/dialog
import glui_shadcn/popover
import glui_shadcn/theme
import glui_shadcn/tokens as t

pub const window = #("Glui · Overlay motion", 520, 360)

pub type Model {
  Model(details: h_popover.State, progress: h_dialog.State)
}

pub type Msg {
  Details(h_popover.Event)
  Progress(h_dialog.Event)
}

fn details_config() {
  h_popover.Config(..h_popover.config("details"), exit: presence.AfterMotion)
}

fn progress_config() {
  h_dialog.Config(..h_dialog.config("progress"), exit: presence.AfterMotion)
}

pub fn init() -> Model {
  Model(h_popover.init(False), h_dialog.init(False))
}

pub fn update(model: Model, msg: Msg) -> Model {
  case msg {
    Details(event) -> {
      let #(next, _, _) =
        h_popover.update(model.details, event, details_config())
      Model(..model, details: next)
    }
    Progress(event) -> {
      let #(next, _, _) =
        h_dialog.update(model.progress, event, progress_config())
      Model(..model, progress: next)
    }
  }
}

fn spinner() {
  let spin =
    m.clip(from: [m.rotate(0)], steps: [
      m.step(to: [m.rotate(360)], over: m.Tween(900, m.Linear)),
    ])
  glui.column([])
  |> glui.attr("a11y_hidden", "true")
  |> glui.style([
    s.w_px(24),
    s.h_px(24),
    s.rounded_px(12),
    s.border_px_token(3, "border"),
    s.border_top_token(3, "text"),
    s.animate(spin, playback: m.DecorativeLoop),
  ])
}

fn control(label) {
  glui.button(label)
  |> glui.style([
    s.h(10),
    s.px(4),
    t.bg(t.Primary),
    t.text(t.PrimaryForeground),
    t.rounded(t.RadiusMd),
    t.focus_visible(),
  ])
}

pub fn view(model: Model) -> glui.Node(Msg) {
  let details = h_popover.connect(model.details, details_config(), Details)
  let progress = h_dialog.connect(model.progress, progress_config(), Progress)
  glui.column([
    glui.row([
      popover.trigger(details, control("File details")),
      dialog.trigger(progress, control("View progress")),
    ])
      |> glui.style([s.gap(3), s.items_center()]),
    popover.animated_content(details, [glui.text("12 photos · 48 MB")]),
    dialog.animated_content(progress, [
      dialog.header([
        dialog.title(progress, "Uploading photos"),
        dialog.description(
          progress,
          "You can close this window while the upload runs.",
        ),
      ]),
      glui.row([spinner(), glui.text("3 of 12 photos")])
        |> glui.style([s.gap(3), s.items_center()]),
      dialog.footer([dialog.close(progress, control("Hide") |> glui.id("hide"))]),
    ]),
  ])
  |> glui.style([
    theme.light(),
    s.w_percent(100),
    s.h_percent(100),
    s.center(),
    s.items_center(),
    s.bg_token("surface"),
    s.text_token("text"),
    ..theme.apply_palette(theme.neutral_light())
  ])
}
