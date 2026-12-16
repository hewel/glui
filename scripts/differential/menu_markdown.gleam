import gleam/option.{Some}
import gleam/string
import glui
import glui/effect
import glui/headless/menu
import glui/i18n
import glui/markdown
import glui/overlay
import glui/subscription
import glui/window

pub type Model {
  Model(bar: menu.MenuBarState, action: String, article: glui.Node(Msg))
}

pub type Msg {
  Navigate(menu.MenuBarUpdate)
  Action(String)
}

fn menus() {
  [
    window.Menu("File", [window.MenuItem("new", "New", True)]),
    window.Menu("Edit", [
      window.MenuItem("undo", "Undo", False),
      window.MenuItem("copy", "Copy", True),
    ]),
  ]
}

pub fn init() {
  let huge = string.repeat("€", 24_000)
  let styled = string.repeat(",[\"text\",\"b\",[]],[\"code\",\"a\",[]]", 159)
  let assert Ok(markdown.Document([paragraph])) =
    markdown.decode(
      "[[\"paragraph\",\"\",[[\"code\",\"a\",[]]"
      <> styled
      <> ",[\"text\",\"b\",[]]]]]",
    )
  let document =
    markdown.Document([paragraph, markdown.Paragraph([markdown.Text(huge)])])
  #(
    Model(
      menu.menu_bar("bar", "editor"),
      "initial",
      markdown.view(i18n.default(), document),
    ),
    effect.none(),
  )
}

pub fn subscriptions(model: Model) {
  subscription.keys(fn(key) {
    Navigate(menu.menu_bar_key(model.bar, menus(), key))
  })
}

pub fn update(model: Model, msg: Msg) {
  case msg {
    Navigate(update) -> #(
      Model(..model, bar: update.state),
      overlay.menu_bar_effect(update, Action),
    )
    Action(id) -> #(Model(..model, action: id), effect.none())
  }
}

pub fn view(model: Model) {
  glui.column([
    overlay.menu_bar(i18n.default(), menus(), model.bar, Navigate),
    glui.button(model.action)
      |> glui.id("editor")
      |> glui.on_click(Action("editor")),
    markdown.view_with(
      markdown.Document([markdown.Link("#section", [markdown.Text("Jump")])]),
      markdown.Options(
        ..markdown.options(i18n.default()),
        on_link: Some(Action),
      ),
    ),
    model.article,
  ])
}
