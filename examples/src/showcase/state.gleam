import gleam/int
import gleam/list
import gleam/option.{type Option, None, Some}
import glui
import glui/color
import glui/date
import glui/effect
import glui/headless/collection.{Item}
import glui/headless/combobox
import glui/headless/command
import glui/headless/dialog
import glui/headless/disclosure
import glui/headless/menu
import glui/headless/menubar
import glui/headless/part
import glui/headless/popover
import glui/headless/presence
import glui/headless/select as h_select
import glui/headless/tabs
import glui/headless/toast as h_toast
import glui/headless/tooltip as h_tooltip
import glui/headless/ui
import glui/markdown
import glui/time
import glui_shadcn/toast
import showcase/data_section
import showcase/forms

pub type Section {
  Overview
  Forms
  Menus
  Overlays
  Navigation
  Pickers
  Data
}

pub const sections = [
  Overview,
  Forms,
  Menus,
  Overlays,
  Navigation,
  Pickers,
  Data,
]

pub fn title(section: Section) {
  case section {
    Overview -> "Overview"
    Forms -> "Inputs & Forms"
    Menus -> "Select & Menus"
    Overlays -> "Overlays & Feedback"
    Navigation -> "Navigation"
    Pickers -> "Pickers & Media"
    Data -> "Data"
  }
}

pub fn key(section: Section) {
  case section {
    Overview -> "overview"
    Forms -> "forms"
    Menus -> "menus"
    Overlays -> "overlays"
    Navigation -> "navigation"
    Pickers -> "pickers"
    Data -> "data"
  }
}

pub type Control {
  Jump
  Search
  Inline
  Go
  View
  Standard
  Rich
  Language
  Actions
  More
  Context
  Modal
  Confirm
  Drawer
  Help
  DatePopup
  Tip(String)
}

pub type Notice {
  Notice(title: String, body: String)
}

pub type MenuValues {
  MenuValues(
    member: Option(String),
    language: Option(String),
    query: String,
    inline: String,
    pinned: Bool,
    layout: String,
  )
}

pub type NavigationValues {
  NavigationValues(
    tab: String,
    vertical: String,
    single: List(String),
    multiple: List(String),
    expanded: Bool,
    page: Int,
  )
}

pub type Media {
  Media(
    day: date.Date,
    clock: time.Time,
    color: color.Color,
    hex: String,
    source: String,
    preview: Result(markdown.Document, markdown.ParseError),
  )
}

pub type Samples {
  Samples(
    progress: Int,
    forms: forms.Model,
    menus: MenuValues,
    side: String,
    nav: NavigationValues,
    media: Media,
    data: data_section.Model,
  )
}

pub type Model {
  Model(
    section: Section,
    dark: Bool,
    contrast: Bool,
    banner: Option(Notice),
    toast: h_toast.State(toast.ToastData),
    ui: ui.State(Control),
    bar: menubar.State,
    search: String,
    samples: Samples,
    width: Int,
    height: Int,
  )
}

pub type Msg {
  Navigate(Section)
  Dark(Bool)
  Contrast(Bool)
  Resize(Int, Int)
  Bar(menubar.Event)
  Ui(ui.Event(Control))
  Toast(h_toast.Event(toast.ToastData))
  ShowNotice
  DismissNotice
  Reset
  Progress(Int)
  Form(forms.Msg)
  Side(String)
  Tab(String)
  Vertical(String)
  Single(List(String))
  Multiple(List(String))
  Expanded(Bool)
  Page(Int)
  Day(date.Date)
  Pick(date.Date)
  Clock(time.Time)
  Hex(String)
  Color(color.Color)
  Source(String)
  Parsed(String, Result(markdown.Document, markdown.ParseError))
  Grid(data_section.Msg)
}

pub fn init(width: Int, height: Int) {
  let assert Ok(day) = date.new(2026, 6, 15)
  let assert Ok(clock) = time.new(9, 30)
  let color = color.from_rgb(37, 99, 235)
  let source =
    "## Markdown preview\n\nTry **bold**, *emphasis* or `inline code`.\n\n- Edit the source\n- See the result"
  let media =
    Media(
      day,
      clock,
      color,
      color.to_string(color),
      source,
      Ok(markdown.Document([])),
    )
  let samples =
    Samples(
      50,
      forms.init(),
      MenuValues(Some("alex"), None, "", "", False, "list"),
      "right",
      NavigationValues("preview", "text", [], [], False, 0),
      media,
      data_section.init(),
    )
  #(
    Model(
      Overview,
      False,
      False,
      None,
      h_toast.init(3),
      ui.init(),
      menubar.init(),
      "",
      samples,
      width,
      height,
    ),
    markdown.parse(source, Parsed(source, _)),
  )
}

pub const bar_items = [Item("go", "Go", False), Item("view", "View", False)]

pub fn bar_config() {
  menubar.config("catalog-bar", collection.from_items(bar_items))
}

pub fn command_config(id: String, query: String) {
  let items =
    list.map(sections, fn(section) { Item(key(section), title(section), False) })
  command.config(id, combobox.filter_items(items, query), query)
}

pub fn member_config(id: String, selected: Option(String)) {
  h_select.Config(
    ..h_select.config(
      id,
      collection.from_items([
        Item("alex", "Alex Morgan", False),
        Item("sam", "Sam Lee (unavailable)", True),
        Item("jo", "Jo Chen", False),
        Item("mia", "Mia Patel", False),
      ]),
      selected,
    ),
    exit: presence.AfterMotion,
  )
}

pub fn language_config(m: MenuValues) {
  let options =
    list.map(["Gleam", "Rust", "TypeScript", "Elixir"], fn(name) {
      Item(name, name, False)
    })
  combobox.Config(
    ..combobox.config(
      "language",
      combobox.filter_items(options, m.query),
      m.query,
      m.language,
    ),
    exit: presence.AfterMotion,
  )
}

pub fn checked(value: Bool) {
  case value {
    True -> glui.Checked
    False -> glui.Unchecked
  }
}

pub fn bar_menu(control: Control, dark: Bool, contrast: Bool) {
  let base = case control {
    Go ->
      menu.config(
        "go",
        list.map(sections, fn(section) {
          menu.action_item(key(section), title(section), False)
        }),
      )
    _ ->
      menu.config("view", [
        menu.checkbox_item_entry("dark", "Dark mode", checked(dark), False),
        menu.checkbox_item_entry(
          "contrast",
          "High contrast",
          checked(contrast),
          False,
        ),
      ])
  }
  menu.Config(..base, exit: presence.AfterMotion)
}

pub fn menu_config(control: Control, m: MenuValues) {
  let pin = menu.checkbox_item_entry("pin", "Pinned", checked(m.pinned), False)
  let remove = menu.action_item("remove", "Clear selection", m.member == None)
  let base = case control {
    Actions ->
      menu.config("actions", [
        menu.action_item("inspect", "Show selection", False),
        pin,
        menu.radio_item_entry("list", "List", m.layout == "list", False),
        menu.radio_item_entry("grid", "Grid", m.layout == "grid", False),
        menu.sub_trigger_entry("more", "Go to", "more", False),
        remove,
      ])
    More ->
      menu.submenu_config("more", "actions-content", [
        menu.action_item("forms", "Inputs & Forms", False),
        menu.action_item("data", "Data", False),
      ])
    _ -> menu.context_config("context", [pin, remove])
  }
  menu.Config(..base, exit: presence.AfterMotion)
}

pub fn dialog_config(control: Control) {
  let base = case control {
    Modal -> dialog.config("dialog")
    Confirm -> dialog.alert_config("confirm")
    Drawer -> dialog.config("sheet")
    _ -> dialog.config("jump")
  }
  dialog.Config(..base, exit: presence.AfterMotion)
}

pub fn popover_config(id: String) {
  popover.Config(..popover.config(id), exit: presence.AfterMotion)
}

pub fn tooltip_config(id: String) {
  h_tooltip.Config(..h_tooltip.config(id), exit: presence.AfterMotion)
}

fn config(m: Model, control: Control) {
  let menus = m.samples.menus
  case control {
    Standard ->
      Some(ui.SelectConfig(member_config("member", menus.member), None))
    Rich -> Some(ui.SelectConfig(member_config("rich", menus.member), None))
    Language -> Some(ui.ComboboxConfig(language_config(menus), None))
    Inline -> Some(ui.CommandConfig(command_config("inline", menus.inline)))
    Search -> Some(ui.CommandConfig(command_config("search", m.search)))
    Jump | Modal | Confirm | Drawer ->
      Some(ui.DialogConfig(dialog_config(control), None))
    Help -> Some(ui.PopoverConfig(popover_config("help"), None))
    DatePopup -> Some(ui.PopoverConfig(popover_config("date"), None))
    Go | View ->
      Some(ui.MenuConfig(bar_menu(control, m.dark, m.contrast), None))
    More -> Some(ui.MenuConfig(menu_config(control, menus), Some(Actions)))
    Context | Actions -> Some(ui.MenuConfig(menu_config(control, menus), None))
    Tip(_) -> None
  }
}

pub fn open(control: Control) {
  Ui(ui.Dialog(control, dialog.Open))
}

pub fn close(control: Control) {
  Ui(ui.Dialog(control, dialog.Close(disclosure.Trigger)))
}

pub fn notify(id: String, title: String, tone: toast.Tone) {
  let urgency = case tone {
    toast.Destructive -> h_toast.Assertive
    _ -> h_toast.Polite
  }
  Toast(h_toast.Push(
    id,
    toast.ToastData(title, None, tone),
    urgency,
    Some(5000),
  ))
}

fn done(m: Model) {
  #(m, effect.none())
}

fn samples(m: Model, samples: Samples) {
  done(Model(..m, samples:))
}

fn navigation(m: Model, nav: NavigationValues) {
  Model(..m, samples: Samples(..m.samples, nav:))
}

fn menus(m: Model, menus: MenuValues) {
  samples(m, Samples(..m.samples, menus:))
}

fn media(m: Model, media: Media) {
  Model(..m, samples: Samples(..m.samples, media:))
}

pub fn update(m: Model, msg: Msg) -> #(Model, effect.Effect(Msg)) {
  let a = m.samples
  let n = a.nav
  let p = a.media
  case msg {
    Navigate(section) ->
      send(Model(..m, section:), ui.CloseAllLayers(disclosure.Programmatic))
    Dark(dark) -> done(Model(..m, dark:))
    Contrast(contrast) -> done(Model(..m, contrast:))
    Resize(width, height) -> done(Model(..m, width:, height:))
    ShowNotice ->
      done(
        Model(
          ..m,
          banner: Some(Notice(
            "Persistent notice",
            "This banner stays open until dismissed.",
          )),
        ),
      )
    DismissNotice -> done(Model(..m, banner: None))
    Toast(event) -> {
      let #(toast, fx) = h_toast.update(m.toast, event)
      #(Model(..m, toast:), effect.map(fx, Toast))
    }
    Bar(event) -> {
      let #(bar, intent, fx) = menubar.update(m.bar, event, bar_config())
      let m = Model(..m, bar:)
      case intent {
        menubar.MenuOpened("go") -> send(m, ui.Menu(Go, menu.Open))
        menubar.MenuOpened(_) -> send(m, ui.Menu(View, menu.Open))
        menubar.Closed(reason) -> send(m, ui.CloseAllLayers(reason))
        _ -> #(m, effect.map(fx, Bar))
      }
    }
    Ui(event) -> send(m, event)
    Reset ->
      send(
        Model(..m, dark: False, contrast: False),
        ui.Dialog(Confirm, dialog.Close(disclosure.Trigger)),
      )
    Progress(progress) ->
      samples(m, Samples(..a, progress: int.clamp(progress, 0, 100)))
    Form(event) -> {
      let fx = case event {
        forms.Density(id) -> effect.focus(part.item_id("density", id))
        _ -> effect.none()
      }
      #(
        Model(..m, samples: Samples(..a, forms: forms.update(a.forms, event))),
        fx,
      )
    }
    Side(side) -> #(
      Model(..m, samples: Samples(..a, side:)),
      effect.focus(part.item_id("side", side)),
    )
    Tab(tab) -> #(
      navigation(m, NavigationValues(..n, tab:)),
      effect.focus(tabs.trigger_id("example", tab)),
    )
    Vertical(vertical) -> #(
      navigation(m, NavigationValues(..n, vertical:)),
      effect.focus(tabs.trigger_id("vertical", vertical)),
    )
    Single(single) -> done(navigation(m, NavigationValues(..n, single:)))
    Multiple(multiple) -> done(navigation(m, NavigationValues(..n, multiple:)))
    Expanded(expanded) -> done(navigation(m, NavigationValues(..n, expanded:)))
    Page(page) -> done(navigation(m, NavigationValues(..n, page:)))
    Day(day) -> #(
      media(m, Media(..p, day:)),
      effect.focus("day-" <> date.to_string(day)),
    )
    Pick(day) if day == p.day ->
      send(m, ui.Popover(DatePopup, popover.Close(disclosure.Trigger)))
    Pick(day) -> #(
      media(m, Media(..p, day:)),
      effect.focus("pick-" <> date.to_string(day)),
    )
    Clock(clock) -> done(media(m, Media(..p, clock:)))
    Color(color) ->
      done(media(m, Media(..p, color:, hex: color.to_string(color))))
    Hex(hex) -> {
      let color = case color.parse(hex) {
        Ok(c) -> c
        Error(_) -> p.color
      }
      done(media(m, Media(..p, color:, hex:)))
    }
    Source(source) -> #(
      media(m, Media(..p, source:)),
      markdown.parse(source, Parsed(source, _)),
    )
    Parsed(source, preview) if source == p.source ->
      done(media(m, Media(..p, preview:)))
    Parsed(_, _) -> done(m)
    Grid(event) ->
      samples(m, Samples(..a, data: data_section.update(a.data, event)))
  }
}

fn send(m: Model, event: ui.Event(Control)) -> #(Model, effect.Effect(Msg)) {
  let #(store, intent, fx) = ui.update(m.ui, event, config(m, _))
  let bar = case ui.top_layer(store) {
    Some(Go) | Some(View) -> m.bar
    _ ->
      case menubar.is_open(m.bar) {
        False -> m.bar
        True ->
          menubar.update(
            m.bar,
            menubar.Close(disclosure.OutsideFocus),
            bar_config(),
          ).0
      }
  }
  let next = Model(..m, ui: store, bar:)
  // The parent owns the submenu highlight; the child owns its layer and focus.
  let #(next, actions) = case event {
    ui.Menu(Actions, _) ->
      case
        menu.open_submenu(ui.menu_state(store, Actions)),
        ui.is_layer_open(store, More)
      {
        Some(_), False -> send(next, ui.Menu(More, menu.Open))
        None, True ->
          send(next, ui.Menu(More, menu.Close(disclosure.Programmatic)))
        _, _ -> handle(next, intent)
      }
    _ -> handle(next, intent)
  }
  case fx == effect.none() {
    True -> #(next, actions)
    False -> #(
      next,
      effect.batch([effect.scope("showcase", effect.map(fx, Ui)), actions]),
    )
  }
}

fn handle(
  m: Model,
  intent: ui.Intent(Control),
) -> #(Model, effect.Effect(Msg)) {
  let v = m.samples.menus
  case intent {
    ui.Opened(Jump) -> {
      let #(next, fx) = send(Model(..m, search: ""), ui.Forget(Search))
      #(next, effect.batch([fx, effect.focus("search-input")]))
    }
    ui.Opened(Modal) -> #(m, effect.focus("dialog-done"))
    ui.Opened(Confirm) -> #(m, effect.focus("confirm-cancel"))
    ui.Opened(Drawer) -> #(m, effect.focus("sheet-done"))
    ui.Opened(Help) -> #(m, effect.focus("help-done"))
    ui.Opened(DatePopup) -> #(
      m,
      effect.focus("pick-" <> date.to_string(m.samples.media.day)),
    )
    ui.Closed(Search, _) -> update(m, close(Jump))
    ui.Closed(More, _) -> send(m, ui.Menu(Actions, menu.CloseSubmenu))
    ui.QueryChanged(Search, search) -> done(Model(..m, search:))
    ui.QueryChanged(Inline, inline) -> menus(m, MenuValues(..v, inline:))
    ui.QueryChanged(Language, query) ->
      menus(m, MenuValues(..v, query:, language: None))
    ui.Cleared(Language) -> menus(m, MenuValues(..v, query: "", language: None))
    ui.Selected(Language, id) ->
      menus(m, MenuValues(..v, query: id, language: Some(id)))
    ui.Selected(Standard, id) | ui.Selected(Rich, id) ->
      menus(m, MenuValues(..v, member: Some(id)))
    ui.Invoked(_, "dark") -> update(m, Dark(!m.dark))
    ui.Invoked(_, "contrast") -> update(m, Contrast(!m.contrast))
    ui.Invoked(_, "pin") -> menus(m, MenuValues(..v, pinned: !v.pinned))
    ui.Invoked(_, "remove") -> menus(m, MenuValues(..v, member: None))
    ui.Invoked(_, id) if id == "list" || id == "grid" ->
      menus(m, MenuValues(..v, layout: id))
    ui.Invoked(_, "inspect") -> {
      let selected = case v.member {
        None -> "No member selected"
        Some(id) -> {
          let assert Ok(item) =
            list.find(
              collection.items(member_config("member", v.member).items),
              fn(item) { item.id == id },
            )
          "Selected: " <> item.label
        }
      }
      update(m, notify("selection", selected, toast.Info))
    }
    ui.Invoked(_, id) -> {
      let assert Ok(section) =
        list.find(sections, fn(section) { key(section) == id })
      update(m, Navigate(section))
    }
    _ -> done(m)
  }
}
