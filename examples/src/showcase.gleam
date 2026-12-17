import gleam/list
import gleam/option.{None, Some}
import glui
import glui/effect
import glui/headless/dialog as h_dialog
import glui/headless/menu as h_menu
import glui/headless/menubar as h_bar
import glui/headless/toast as h_toast
import glui/headless/ui
import glui/style as s
import glui/subscription
import glui_shadcn/alert
import glui_shadcn/breadcrumb
import glui_shadcn/button
import glui_shadcn/command
import glui_shadcn/dropdown_menu
import glui_shadcn/layout.{column, container, row, spacer, stack}
import glui_shadcn/menubar
import glui_shadcn/scroll_area
import glui_shadcn/separator.{separator}
import glui_shadcn/sidebar
import glui_shadcn/switch
import glui_shadcn/theme
import glui_shadcn/toast
import glui_shadcn/tokens as t
import glui_shadcn/typography.{heading, muted}
import showcase/data_section
import showcase/forms
import showcase/menus
import showcase/navigation
import showcase/overlays
import showcase/overview
import showcase/pickers
import showcase/state.{
  type Model, type Msg, type Samples, type Section, Data, Forms, Go, Jump, Menus,
  Navigate, Navigation, Overlays, Overview, Pickers, Search, Ui, View,
}

pub const window = #("shadcn/ui · Component catalog", 1180, 840)

pub fn init() -> #(Model, effect.Effect(Msg)) {
  let #(_, width, height) = window
  state.init(width, height)
}

pub fn update(model: Model, msg: Msg) -> #(Model, effect.Effect(Msg)) {
  state.update(model, msg)
}

pub fn subscriptions(_model: Model) -> subscription.Subscription(Msg) {
  subscription.batch([
    subscription.key("Ctrl+k", state.open(Jump)),
    subscription.key("Meta+k", state.open(Jump)),
    subscription.resize(state.Resize),
  ])
}

pub fn view(model: Model) -> glui.Node(Msg) {
  let shell =
    stack([
      row([
        rail(model.section),
        column([
          header(model.bar, model.dark, model.contrast),
          separator(),
          glui.keyed_list_by(
            items: [#(model.section, model.samples, model.ui)],
            key: fn(item) { state.key(item.0) },
            render: page,
          )
            |> glui.style([s.grow(), s.basis_px(0), s.min_h(0), s.stretch()]),
        ])
          |> glui.style([s.grow(), s.basis_px(0), s.min_w(0), s.h_percent(100)]),
      ])
        |> glui.style([s.w_percent(100), s.h_percent(100), s.stretch()]),
      toast.toaster("toasts", "Notifications", model.toast, state.Toast)
        |> dismissible(),
      ..layers(
        model.ui,
        model.samples,
        model.search,
        model.dark,
        model.contrast,
        model.width,
        model.height,
      )
    ])
    |> glui.style([s.w_percent(100), s.h_percent(100)])
  let layers = case model.banner {
    None -> [shell]
    Some(notice) -> [
      shell,
      alert.alert(alert.Info, [
        row([
          column([alert.title(notice.title), alert.description(notice.body)])
            |> glui.style([s.grow(), s.min_w(0), s.gap(1)]),
          button.icon_button(
            "showcase-notice-dismiss",
            "close",
            "Dismiss notice",
            button.Ghost,
            False,
            state.DismissNotice,
          ),
        ])
        |> glui.style([s.gap(3)]),
      ])
        |> glui.label(notice.title)
        |> glui.style([s.w(96), s.max_w_percent(90), s.margin(5)]),
    ]
  }
  stack(layers)
  |> glui.style([
    s.w_percent(100),
    s.h_percent(100),
    s.clip(),
    s.items_end(),
    t.bg(t.Background),
    t.text(t.Foreground),
    ..case model.dark {
      True -> [theme.dark(), ..theme.apply_palette(theme.neutral_dark())]
      False -> [theme.light(), ..theme.apply_palette(theme.neutral_light())]
    }
  ])
  |> theme.high_contrast(model.contrast)
}

// The toaster's close icon is a role=button row. Native OnClick requires
// a Button; keep the component's styling and use a row listener instead.
fn dismissible(node: glui.Node(Msg)) -> glui.Node(Msg) {
  case node {
    glui.OnClick(icon, state.Toast(h_toast.Dismiss(id)) as dismiss) ->
      icon |> glui.id("dismiss-" <> id) |> glui.on("click", fn(_) { dismiss })
    glui.Decorated(child, attr) -> glui.Decorated(dismissible(child), attr)
    glui.Styled(child, styles) -> glui.Styled(dismissible(child), styles)
    glui.Handle(child, name, capture, handler) ->
      glui.Handle(dismissible(child), name, capture, handler)
    glui.Column(children) -> glui.column(list.map(children, dismissible))
    glui.Row(children) -> glui.row(list.map(children, dismissible))
    glui.Keyed(entries) ->
      glui.Keyed(
        list.map(entries, fn(entry) {
          #(entry.0, fn() { dismissible(entry.1()) })
        }),
      )
    glui.WithLifecycle(child, lifecycle) ->
      glui.WithLifecycle(dismissible(child), lifecycle)
    _ -> node
  }
}

fn rail(current: Section) {
  let items =
    list.map(state.sections, fn(section) {
      sidebar.item(
        "nav-" <> state.key(section),
        None,
        state.title(section),
        current == section,
        False,
        Navigate(section),
      )
    })
  sidebar.sidebar(
    "catalog",
    "Component sections",
    [heading(2, "shadcn/ui"), muted("Component catalog")],
    items,
    [separator(), muted("Ctrl+K to jump")],
  )
  |> glui.style([
    s.w(56),
    s.h_percent(100),
    s.at_max_width(920, [s.w(46), s.p(2)]),
  ])
}

fn header(bar, dark, contrast) {
  let parts = h_bar.connect(bar, state.bar_config(), state.Bar)
  row([
    menubar.bar(parts, list.map(state.bar_items, menubar.trigger(parts, _))),
    button.outline("Search sections…   Ctrl+K", state.open(Jump))
      |> glui.id("jump-trigger"),
    spacer(),
    switch.switch("theme", "Dark mode", dark, False, state.Dark),
    switch.switch("contrast", "High contrast", contrast, False, state.Contrast),
  ])
  |> glui.style([
    s.gap(4),
    s.py(3),
    s.px(6),
    s.wrap(),
    s.at_max_width(900, [s.px(3), s.gap(2)]),
  ])
}

fn page(item: #(Section, Samples, ui.State(state.Control))) {
  let #(section, a, store) = item
  let content = case section {
    Overview -> overview.view(a.progress)
    Forms -> forms.view(a.forms) |> glui.map(state.Form)
    Menus -> menus.view(a.menus, store)
    Overlays -> overlays.view(a.side, store)
    Navigation -> navigation.view(a.nav)
    Pickers -> pickers.view(a.media, store)
    Data -> data_section.view(a.data) |> glui.map(state.Grid)
  }
  let title = state.title(section)
  scroll_area.scroll_area("catalog-" <> state.key(section), [
    container(1024, [
      breadcrumb.breadcrumb("Current section", [
        breadcrumb.Link("catalog-home", "Components", Navigate(Overview)),
        breadcrumb.Current(title),
      ]),
      heading(1, title),
      separator(),
      content,
    ])
    |> glui.style([s.gap(5), s.px(9), s.py(6), s.at_max_width(920, [s.px(4)])]),
  ])
  |> glui.role("main")
  |> glui.style([s.h_percent(100)])
}

fn layers(store, a: Samples, query, dark, contrast, width, height) {
  let jump = ui.dialog(store, Jump, state.dialog_config(Jump), Ui)
  let go = ui.menu(store, Go, state.bar_menu(Go, dark, contrast), Ui)
  let view_menu = ui.menu(store, View, state.bar_menu(View, dark, contrast), Ui)
  list.flatten([
    case h_dialog.parts_mounted(jump) {
      False -> []
      True -> [
        command.command_dialog(
          jump,
          ui.command(store, Search, state.command_config("search", query), Ui),
          "Jump to section",
          "Search sections…",
          "No matching sections",
        ),
      ]
    },
    case h_menu.mounted(go) {
      False -> []
      True -> [dropdown_menu.content(go, dropdown_menu.entries(go))]
    },
    case h_menu.mounted(view_menu) {
      False -> []
      True -> [
        dropdown_menu.content(view_menu, dropdown_menu.entries(view_menu)),
      ]
    },
    menus.layers(store, a.menus, width, height),
    overlays.layers(store, a.side),
  ])
}
