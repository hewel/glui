import gleam/int
import gleam/list
import gleam/option.{None, Some}
import glui
import glui/anchor
import glui/headless/collection
import glui/headless/menu
import glui/headless/select as h_select
import glui/headless/ui
import glui/style as s
import glui_shadcn/avatar
import glui_shadcn/badge
import glui_shadcn/combobox
import glui_shadcn/command
import glui_shadcn/context_menu
import glui_shadcn/dropdown_menu as dropdown
import glui_shadcn/layout.{column, grid, row, spacer}
import glui_shadcn/select
import glui_shadcn/tokens as t
import glui_shadcn/typography.{heading, muted, small}
import showcase/state.{
  type MenuValues, Actions, Context, Inline, Language, More, Rich, Standard, Ui,
}

fn member(item: collection.Item) {
  let #(initials, role) = case item.id {
    "alex" -> #("AM", "Owner")
    "sam" -> #("SL", "Viewer")
    "jo" -> #("JC", "Editor")
    _ -> #("MP", "Viewer")
  }
  [
    avatar.avatar(None, initials, item.label, t.Sm),
    small(item.label),
    spacer(),
    badge.badge_with(badge.Secondary, role, badge.styles()),
  ]
}

fn rich(parts) {
  let children = case h_select.selected_item(parts) {
    Some(item) -> member(item)
    None -> [muted("Choose a member")]
  }
  let trigger = select.trigger_content(parts, children, select.styles())
  case h_select.mounted(parts) {
    False -> column([trigger])
    True -> {
      let items =
        list.map(h_select.rows(parts), fn(r) {
          select.row_item_content(r, member(r.item), select.styles())
        })
      column([trigger, select.content(parts, items)])
    }
  }
}

fn parts(store, control, values) {
  ui.menu(store, control, state.menu_config(control, values), Ui)
}

fn target(store, m: MenuValues) {
  let pin = case m.pinned {
    True -> "Pinned"
    False -> "Not pinned"
  }
  let panel =
    column([
      small("Right-click for actions"),
      muted(pin <> " · " <> m.layout <> " view"),
    ])
    |> glui.style([
      s.items_center(),
      s.center(),
      s.gap(2),
      s.p(6),
      t.border(t.Border),
      t.rounded(t.RadiusLg),
      t.focus_visible(),
    ])
  context_menu.trigger(parts(store, Context, m), panel)
  |> glui.tab_index(0)
  |> glui.label("Selection actions")
}

pub fn view(m: MenuValues, store) {
  let standard =
    ui.select(store, Standard, state.member_config("member", m.member), Ui)
  let custom = ui.select(store, Rich, state.member_config("rich", m.member), Ui)
  let language = ui.combobox(store, Language, state.language_config(m), Ui)
  let commands =
    ui.command(store, Inline, state.command_config("inline", m.inline), Ui)
  let trigger =
    glui.button("Actions")
    |> glui.style([
      s.h(10),
      s.px(4),
      t.border(t.Input),
      t.rounded(t.RadiusMd),
      s.hover([t.bg(t.Accent)]),
      t.focus_visible(),
    ])
  column([
    heading(3, "Select"),
    muted("Both pickers share the same selection."),
    grid(2, [
      column([small("Member"), select.select(standard, "Choose a member")])
        |> glui.style([s.gap(2)]),
      column([small("Member with role"), rich(custom)])
        |> glui.style([s.gap(2)]),
    ])
      |> glui.style([s.gap(5), s.at_max_width(980, [s.grid(1)])]),
    heading(3, "Combobox"),
    combobox.combobox_with(
      language,
      "Search languages…",
      "No matching languages",
      True,
      combobox.styles(),
    ),
    row([
      heading(3, "Dropdown menu"),
      dropdown.trigger(parts(store, Actions, m), trigger),
    ])
      |> glui.style([s.gap(4)]),
    heading(3, "Context menu"),
    target(store, m),
    heading(3, "Command"),
    command.command(commands, "Find a section…", "No matching sections"),
  ])
  |> glui.style([s.gap(4)])
}

pub fn layers(store, m: MenuValues, width, height) {
  let actions = parts(store, Actions, m)
  let more = parts(store, More, m)
  let context = parts(store, Context, m)
  list.flatten([
    case menu.mounted(actions) {
      False -> []
      True -> {
        let assert [inspect, pin, list, grid, sub_item, remove] =
          state.menu_config(Actions, m).entries
        [
          dropdown.content(actions, [
            dropdown.item(actions, inspect.item, None),
            dropdown.checkbox_item(
              actions,
              pin.item,
              state.checked(m.pinned),
              None,
            ),
            dropdown.separator(),
            dropdown.label("Layout"),
            dropdown.radio_item(actions, list.item, m.layout == "list", None),
            dropdown.radio_item(actions, grid.item, m.layout == "grid", None),
            dropdown.separator(),
            dropdown.sub_trigger(actions, sub_item.item, "more"),
            dropdown.item_with(
              actions,
              remove.item,
              None,
              dropdown.Destructive,
              dropdown.styles(),
            ),
          ]),
        ]
      }
    },
    case menu.mounted(more) {
      False -> []
      True -> [dropdown.sub_content(more, dropdown.entries(more))]
    },
    case menu.mounted(context) {
      False -> []
      True -> {
        let panel = context_menu.content(context, dropdown.entries(context))
        case menu.anchor_point(context) {
          None -> [
            anchor.attach(
              panel,
              anchor.Id("context-trigger"),
              anchor.placement(anchor.Bottom),
            ),
          ]
          Some(#(x, y)) -> [
            panel
            |> glui.style([
              s.w_px(220),
              s.left(int.clamp(x, 0, int.max(0, width - 220))),
              s.top(int.clamp(y, 0, int.max(0, height - 112))),
            ]),
          ]
        }
      }
    },
  ])
}
