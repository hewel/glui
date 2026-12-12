import effect
import lusx
import lusx/style as s
import lusx/theme
import ui
import ui/assets as media
import ui/components as c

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
    Choose(format, target) -> #(Model(..model, format: format), case target {
      "" -> effect.none()
      _ -> effect.focus(target)
    })
    ToggleBoard -> #(
      Model(..model, dark_board: !model.dark_board),
      effect.none(),
    )
  }
}

pub fn view(model: Model) -> ui.Node(Msg) {
  let #(name, extension, details) = case model.format {
    Svg -> #("SVG", "svg", "矢量原稿 · 渐变、裁剪与透明边缘")
    Png -> #("PNG", "png", "无损图像 · 保留透明边缘")
    Jpeg -> #("JPEG", "jpg", "有损图像 · 米白底色已合成")
    Webp -> #("WebP", "webp", "压缩图像 · 保留透明边缘")
  }
  let filename = "tidal-chart." <> extension
  c.column([
    c.column([
      c.heading("资源预览", 1),
      muted("同一张潮汐图，比较四种随应用打包的文件格式。"),
    ])
      |> lusx.inline([s.gap(2)]),
    c.row([
      c.tabs(
        "format",
        "图像格式",
        [
          c.Choice("svg", Svg, "SVG", False),
          c.Choice("png", Png, "PNG", False),
          c.Choice("jpeg", Jpeg, "JPEG", False),
          c.Choice("webp", Webp, "WebP", False),
        ],
        model.format,
        Choose,
      )
        |> lusx.inline([s.gap(1)]),
      c.button(
        "asset-board",
        case model.dark_board {
          True -> "浅色底板"
          False -> "深色底板"
        },
        c.Secondary,
        False,
        ToggleBoard,
      ),
    ])
      |> lusx.inline([s.wrap(), s.gap(2), s.between()]),
    c.card([
      c.row([c.heading("潮汐测绘图", 2), c.badge(name, c.Neutral)]),
      media.image("assets/" <> filename, "潮汐测绘图 · " <> name)
        |> lusx.inline([
          s.h_px(284),
          s.at_max_width(650, [s.h_px(188)]),
          s.bg(case model.dark_board {
            True -> 0x2f4943
            False -> 0xeaf0e9
          }),
        ]),
      c.row([
        media.family(c.text(filename), "monospace"),
        muted(details),
      ])
        |> lusx.inline([s.between(), s.wrap(), s.gap(2)]),
    ]),
    c.row([
      c.column([
        c.heading("随应用加载的字体", 3),
        c.text("COAST / 046")
          |> media.font("assets/lusx-grid.ttf")
          |> lusx.inline([s.text_px(29), s.text_token("accent")]),
      ])
        |> lusx.inline([s.gap(1), s.grow()]),
      c.column([
        c.heading("通用线框图标", 3),
        c.row([
          media.icon(media.Folder, "文件夹"),
          media.icon(media.Image, "图像"),
          media.icon(media.Type, "字体"),
          media.icon(media.Download, "下载"),
        ])
          |> lusx.inline([s.h(10), s.gap(5), s.text_token("accent")]),
      ])
        |> lusx.inline([s.gap(1), s.grow()]),
    ])
      |> lusx.inline([s.gap(6), s.wrap(), s.items_start(), s.px(2)]),
  ])
  |> ui.role("main")
  |> lusx.inline([
    s.w_percent(100),
    s.h_percent(100),
    s.px(8),
    s.py(5),
    s.gap(4),
    s.scroll(),
    s.at_max_width(650, [s.px(4), s.py(4)]),
    s.bg_token("surface"),
    theme.light(),
    theme.token("accent", 0x235c50),
    theme.token("surface", 0xf3f5f0),
    theme.token("selection", 0xe1ede5),
    theme.token("border", 0xd3ded6),
  ])
}

fn muted(text: String) -> ui.Node(msg) {
  c.text(text) |> lusx.inline([s.text_px(13), s.text_token("muted")])
}
