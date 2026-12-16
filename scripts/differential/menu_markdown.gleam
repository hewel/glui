import gleam/list
import gleam/option.{None, Some}
import gleam/string
import glui
import glui/anchor
import glui/effect
import glui/headless/collection
import glui/headless/menu
import glui/headless/menubar as bar
import glui/markdown
import glui/subscription
import glui_shadcn/button
import glui_shadcn/dropdown_menu
import glui_shadcn/layout
import glui_shadcn/markdown as render
import glui_shadcn/menubar
import glui_shadcn/typography

pub type Model {
  Model(
    bar: bar.State,
    menu: menu.State,
    action: String,
    article: glui.Node(Msg),
  )
}

pub type Msg {
  Bar(bar.Event)
  Menu(String, menu.Event)
  Action(String)
  Ignore
}

const menus = [
  collection.Item("file", "File", False),
  collection.Item("edit", "Edit", False),
]

fn bar_config() {
  bar.config("bar", collection.from_items(menus))
}

fn config(id) {
  let entries = case id {
    "file" -> [menu.action_item("new", "New", False)]
    _ -> [
      menu.action_item("undo", "Undo", True),
      menu.action_item("copy", "Copy", False),
    ]
  }
  menu.Config(
    ..menu.config(id, entries),
    anchor_mode: menu.TriggerAnchor(
      anchor.placement(anchor.Bottom)
      |> anchor.gap(4),
    ),
  )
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
    Model(bar.init(), menu.init(), "initial", render.view(document)),
    effect.none(),
  )
}

pub fn subscriptions(_) {
  subscription.keys(fn(key) {
    case key {
      "F10" | "Alt" -> Bar(bar.ActivateKey)
      _ -> Ignore
    }
  })
}

fn restore(model: Model) {
  #(Model(..model, bar: bar.init(), menu: menu.init()), effect.focus("editor"))
}

fn navigate(model: Model, id, event) {
  let #(state, intent, fx) = menu.update(model.menu, event, config(id))
  case intent {
    menu.Invoked(action) -> restore(Model(..model, action:))
    menu.Closed(_) -> restore(model)
    _ -> #(Model(..model, menu: state), effect.map(fx, Menu(id, _)))
  }
}

pub fn update(model: Model, msg: Msg) {
  case msg {
    Bar(event) -> {
      let #(state, intent, fx) = bar.update(model.bar, event, bar_config())
      let next = Model(..model, bar: state)
      case intent {
        bar.MenuOpened(id) ->
          navigate(Model(..next, menu: menu.init()), id, menu.Open)
        bar.Closed(_) -> restore(next)
        _ -> #(next, effect.map(fx, Bar))
      }
    }
    Menu(id, event) ->
      case bar.open_menu(model.bar) == Some(id) {
        True -> navigate(model, id, event)
        False -> #(model, effect.none())
      }
    Action(id) -> #(Model(..model, action: id), effect.none())
    Ignore -> #(model, effect.none())
  }
}

fn triggers(model: Model) {
  let parts = bar.connect(model.bar, bar_config(), Bar)
  menubar.bar(parts, list.map(menus, menubar.trigger(parts, _)))
}

pub fn view(model: Model) {
  layout.column([
    layout.row([triggers(model)]),
    case bar.open_menu(model.bar) {
      None -> layout.box([])
      Some(id) -> {
        let popup = menu.connect(model.menu, config(id), Menu(id, _))
        // Consume the dismissing press so it cannot clear the restored editor focus.
        dropdown_menu.content(popup, dropdown_menu.entries(popup))
        |> glui.attr("outside_pointer", "block")
      }
    },
    layout.row([
      button.button(model.action, Action("editor")) |> glui.id("editor"),
    ]),
    layout.section([
      typography.muted("Article"),
      render.view_with(
        markdown.Document([markdown.Link("#section", [markdown.Text("Jump")])]),
        render.Options(..render.options(), on_link: Some(Action)),
      ),
      layout.column([model.article]),
    ]),
  ])
}
