import gleam/list
import gleam/option.{Some}
import glui
import glui/assets as media
import glui/effect
import glui/headless/collection
import glui/style as s
import glui_shadcn/badge
import glui_shadcn/button
import glui_shadcn/card
import glui_shadcn/layout
import glui_shadcn/tabs
import glui_shadcn/typography
import lui_theme

pub const window = #("组件库 · 资源预览", 940, 720)

pub const permissions = []

type Format {
  Svg
  Png
  Jpeg
  Webp
}

pub opaque type Model {
  Model(format: Format, dark_board: Bool)
}

pub opaque type Msg {
  Choose(Format, String)
  ToggleBoard
}

pub fn init() -> #(Model, effect.Effect(Msg)) {
  #(Model(Svg, False), effect.none())
}

pub fn update(model: Model, msg: Msg) -> #(Model, effect.Effect(Msg)) {
  case msg {
    Choose(format, target) -> #(
      Model(..model, format: format),
      effect.focus(target),
    )
    ToggleBoard -> #(
      Model(..model, dark_board: !model.dark_board),
      effect.none(),
    )
  }
}

pub fn view(model: Model) -> glui.Node(Msg) {
  let #(name, extension, details) = case model.format {
    Svg -> #("SVG", "svg", "矢量原稿 · 渐变、裁剪与透明边缘")
    Png -> #("PNG", "png", "无损图像 · 保留透明边缘")
    Jpeg -> #("JPEG", "jpg", "有损图像 · 米白底色已合成")
    Webp -> #("WebP", "webp", "压缩图像 · 保留透明边缘")
  }
  let filename = "tidal-chart." <> extension
  let formats = [
    #(collection.Item("svg", "SVG", False), Svg),
    #(collection.Item("png", "PNG", False), Png),
    #(collection.Item("jpeg", "JPEG", False), Jpeg),
    #(collection.Item("webp", "WebP", False), Webp),
  ]
  let assert Ok(#(selected, _)) =
    list.find(formats, fn(entry) { entry.1 == model.format })
  let items = list.map(formats, fn(entry) { entry.0 })
  let parts =
    tabs.connect(
      "format",
      items,
      Some(selected.id),
      glui.Horizontal,
      False,
      True,
      fn(id) {
        let assert Ok(#(_, format)) =
          list.find(formats, fn(entry) { entry.0.id == id })
        Choose(format, "format-" <> id)
      },
    )
  layout.column([
    layout.column([
      typography.heading(1, "资源预览"),
      muted("同一张潮汐图，比较四种随应用打包的文件格式。"),
    ])
      |> glui.style([s.gap(3), s.stretch(), s.start()])
      |> glui.style([s.gap(2)]),
    layout.row([
      tabs.list(
        parts,
        list.map(items, fn(item) {
          tabs.trigger(parts, item)
          |> glui.id("format-" <> item.id)
          |> glui.label(item.label)
          |> glui.style([s.grow()])
        }),
      )
        |> glui.label("图像格式")
        |> glui.style([s.gap(1)]),
      button.secondary(
        case model.dark_board {
          True -> "浅色底板"
          False -> "深色底板"
        },
        ToggleBoard,
      )
        |> glui.id("asset-board")
        |> glui.role("button")
        |> glui.label(case model.dark_board {
          True -> "浅色底板"
          False -> "深色底板"
        })
        |> glui.tab_index(0),
    ])
      |> glui.style([s.gap(3), s.items_center(), s.start()])
      |> glui.style([s.wrap(), s.gap(2), s.between()]),
    card.card([
      layout.row([
        typography.heading(2, "潮汐测绘图"),
        badge.badge_with(badge.Secondary, name, badge.styles()),
      ])
        |> glui.style([s.gap(3), s.items_center(), s.start()]),
      media.image("assets/" <> filename, "潮汐测绘图 · " <> name)
        |> glui.style([
          s.h_px(284),
          s.rounded_px(8),
          s.corners_continuous(),
          s.at_max_width(650, [s.h_px(188)]),
          s.bg(case model.dark_board {
            True -> lui_theme.sunken_dark
            False -> lui_theme.bg_light
          }),
        ]),
      layout.row([
        media.family(typography.text(filename), "monospace"),
        muted(details),
      ])
        |> glui.style([s.gap(3), s.items_center(), s.start()])
        |> glui.style([s.between(), s.wrap(), s.gap(2)]),
    ])
      |> glui.style([s.p(5), s.gap(3)])
      |> lui_theme.card_corners()
      |> glui.id("format-panel-" <> selected.id)
      |> glui.role("tabpanel")
      |> glui.labelled_by(["format-" <> selected.id]),
    layout.row([
      layout.column([
        typography.heading(3, "随应用加载的字体"),
        typography.text("COAST / 046")
          |> media.font("assets/glui-grid.ttf")
          |> glui.style([s.text_px(29), s.text_token("accent")]),
      ])
        |> glui.style([s.gap(3), s.stretch(), s.start()])
        |> glui.style([s.gap(1), s.grow()]),
      layout.column([
        typography.heading(3, "通用线框图标"),
        layout.row([
          media.icon(media.Folder, "文件夹"),
          media.icon(media.Image, "图像"),
          media.icon(media.Type, "字体"),
          media.icon(media.Download, "下载"),
        ])
          |> glui.style([s.gap(3), s.items_center(), s.start()])
          |> glui.style([s.h(10), s.gap(5), s.text_token("accent")]),
      ])
        |> glui.style([s.gap(3), s.stretch(), s.start()])
        |> glui.style([s.gap(1), s.grow()]),
    ])
      |> glui.style([s.gap(3), s.items_center(), s.start()])
      |> glui.style([s.gap(6), s.wrap(), s.items_start(), s.px(2)]),
  ])
  |> glui.style([s.gap(3), s.stretch(), s.start()])
  |> glui.role("main")
  |> glui.style([
    s.w_percent(100),
    s.h_percent(100),
    s.px(8),
    s.py(5),
    s.gap(4),
    s.scroll(),
    s.at_max_width(650, [s.px(4), s.py(4)]),
    s.bg_token("surface"),
    s.text_token("text"),
  ])
  |> lui_theme.dark()
}

fn muted(text: String) -> glui.Node(msg) {
  typography.text(text) |> glui.style([s.text_px(13), s.text_token("muted")])
}
