//// Floating surfaces rendered above, and outside the clip of, the main content.

import gleam/int
import gleam/list
import gleam/option.{type Option, None, Some}
import gleam/string
import glui
import glui/components as c
import glui/effect
import glui/forms
import glui/headless/disclosure
import glui/headless/menu as navigation
import glui/i18n
import glui/overlay/anchor as wire
import glui/overlay/choices
import glui/style as s
import glui/window

/// Logical pixels relative to the root portal, not to the event's target node.
pub type Rect {
  Rect(x: Int, y: Int, width: Int, height: Int)
}

/// Logical width and height of the portal host.
pub type Viewport {
  Viewport(width: Int, height: Int)
}

/// Placement policies. `Below` flips above the anchor when that gives more room.
pub type Position {
  Center
  RightEdge
  Below(Rect)
  At(x: Int, y: Int)
}

pub type Side {
  Top
  Right
  Bottom
  Left
}

/// `Center` already names a legacy Position. Start and End follow the
/// horizontal reading direction above and below the anchor.
pub type Align {
  Start
  AlignCenter
  End
}

/// Gap and viewport padding are logical pixels, each from 0 through 16384.
pub type Placement {
  Placement(
    side: Side,
    align: Align,
    gap: Int,
    padding: Int,
    flip: Bool,
    shift: Bool,
  )
}

pub fn placement(side: Side) -> Placement {
  Placement(side, Start, 8, 8, True, True)
}

/// Float outside normal layout, relative to the immediate parent.
pub fn anchor_parent(
  node: glui.Node(msg),
  placement: Placement,
) -> glui.Node(msg) {
  anchor(node, "parent", placement)
}

/// Float relative to a unique, enabled `glui.id` in the active modal scope.
/// The ID must be nonempty and at most 256 UTF-8 bytes. The surface hides
/// while its anchor is unavailable or completely clipped.
pub fn anchor_to(
  node: glui.Node(msg),
  id: String,
  placement: Placement,
) -> glui.Node(msg) {
  anchor(node, "id:" <> id, placement)
}

fn anchor(
  node: glui.Node(msg),
  target: String,
  p: Placement,
) -> glui.Node(msg) {
  let side = case p.side {
    Top -> "top"
    Right -> "right"
    Bottom -> "bottom"
    Left -> "left"
  }
  let align = case p.align {
    Start -> "start"
    AlignCenter -> "center"
    End -> "end"
  }
  wire.attach(node, target, side, align, p.gap, p.padding, p.flip, p.shift)
}

/// A tooltip with explicit runtime placement, using the same controlled state
/// and events as `components.tooltip`.
pub fn tooltip_with_placement(
  trigger: glui.Node(msg),
  value: String,
  state: c.TooltipState,
  change: fn(c.TooltipState) -> msg,
  placement: Placement,
) -> glui.Node(msg) {
  c.tooltip_with_placement(trigger, value, state, change, anchor_parent(
    _,
    placement,
  ))
}

type Location {
  Fixed(Viewport, Position)
  Anchored(String, Placement)
}

/// A surface's preferred size. It becomes scrollable when the viewport is smaller.
pub type Surface {
  Surface(id: String, title: String, width: Int, height: Int)
}

/// Close paths are delivered as application messages, so callers can restore the
/// opener's focus and can decline dismissal when work has not been saved.
pub type Dismiss(msg) {
  Dismiss(escape: msg, outside: Option(msg), ignore: msg)
}

/// Calculate the on-screen rectangle for a surface in logical pixels. Anchored
/// surfaces keep an 8 px gap where possible; all edges stay in the viewport.
pub fn place(
  viewport: Viewport,
  position: Position,
  width: Int,
  height: Int,
) -> Rect {
  let Viewport(width: vw, height: vh) = viewport
  let margin = case position {
    RightEdge -> 0
    _ -> int.min(8, int.max(0, { int.min(vw, vh) - 1 } / 2))
  }
  let width = int.clamp(width, 0, int.max(0, vw - margin * 2))
  let height = case position {
    RightEdge -> int.max(0, vh)
    _ -> int.clamp(height, 0, int.max(0, vh - margin * 2))
  }
  let #(x, y) = case position {
    Center -> #({ vw - width } / 2, { vh - height } / 2)
    RightEdge -> #(vw - width, 0)
    At(x, y) -> #(x, y)
    Below(anchor) -> {
      let below = anchor.y + anchor.height + 8
      let above = anchor.y - 8
      let y = case
        below + height > vh - margin && { above - margin > vh - margin - below }
      {
        True -> above - height
        False -> below
      }
      #(anchor.x, y)
    }
  }
  Rect(
    int.clamp(x, margin, int.max(margin, vw - margin - width)),
    int.clamp(y, margin, int.max(margin, vh - margin - height)),
    width,
    height,
  )
}

/// Place this once at the root. Later layers paint above earlier ones; scrolling
/// and clipping of `content` do not affect the layers. Keep the opener mounted.
/// If a modal is active, input is restricted to the topmost modal branch.
pub fn portal(
  content: glui.Node(msg),
  layers: List(glui.Node(msg)),
) -> glui.Node(msg) {
  c.stack([content, ..layers])
  |> glui.style([s.w_percent(100), s.h_percent(100), s.clip()])
}

/// A centered modal dialog. The host restricts Tab and pointer interaction to the
/// active modal and restores its invoker; request a specific initial focus with
/// `effect.focus` or `glui.focus` on a child control.
pub fn dialog(
  viewport: Viewport,
  surface: Surface,
  dismiss: Dismiss(msg),
  body: List(glui.Node(msg)),
) -> glui.Node(msg) {
  dialog_localized(i18n.english(), viewport, surface, dismiss, body)
}

pub fn dialog_localized(
  labels: i18n.Labels,
  viewport: Viewport,
  surface: Surface,
  dismiss: Dismiss(msg),
  body: List(glui.Node(msg)),
) -> glui.Node(msg) {
  floating(
    labels,
    Fixed(viewport, Center),
    surface,
    disclosure.Modal,
    dismiss,
    body,
  )
}

/// A right-edge modal drawer with scrollable contents and the same focus and
/// dismissal contract as `dialog`.
pub fn drawer(
  viewport: Viewport,
  surface: Surface,
  dismiss: Dismiss(msg),
  body: List(glui.Node(msg)),
) -> glui.Node(msg) {
  drawer_localized(i18n.english(), viewport, surface, dismiss, body)
}

pub fn drawer_localized(
  labels: i18n.Labels,
  viewport: Viewport,
  surface: Surface,
  dismiss: Dismiss(msg),
  body: List(glui.Node(msg)),
) -> glui.Node(msg) {
  floating(
    labels,
    Fixed(viewport, RightEdge),
    surface,
    disclosure.Modal,
    dismiss,
    body,
  )
}

/// A nonmodal surface. Use `effect.focus` to enter and restore the opener on
/// dismissal. Tab cycles within the open surface until the user dismisses it.
pub fn popover(
  viewport: Viewport,
  anchor: Rect,
  surface: Surface,
  dismiss: Dismiss(msg),
  body: List(glui.Node(msg)),
) -> glui.Node(msg) {
  popover_localized(i18n.english(), viewport, anchor, surface, dismiss, body)
}

pub fn popover_localized(
  labels: i18n.Labels,
  viewport: Viewport,
  anchor: Rect,
  surface: Surface,
  dismiss: Dismiss(msg),
  body: List(glui.Node(msg)),
) -> glui.Node(msg) {
  floating(
    labels,
    Fixed(viewport, Below(anchor)),
    surface,
    disclosure.Popover,
    dismiss,
    body,
  )
}

/// Follow the live bounds of a unique trigger in the same modal scope.
pub fn anchored_popover(
  anchor_id: String,
  placement: Placement,
  surface: Surface,
  dismiss: Dismiss(msg),
  body: List(glui.Node(msg)),
) -> glui.Node(msg) {
  anchored_popover_localized(
    i18n.english(),
    anchor_id,
    placement,
    surface,
    dismiss,
    body,
  )
}

pub fn anchored_popover_localized(
  labels: i18n.Labels,
  anchor_id: String,
  placement: Placement,
  surface: Surface,
  dismiss: Dismiss(msg),
  body: List(glui.Node(msg)),
) -> glui.Node(msg) {
  floating(
    labels,
    Anchored(anchor_id, placement),
    surface,
    disclosure.Popover,
    dismiss,
    body,
  )
}

/// Bind `context_menu` to a control. Native right click, Context Menu and Shift+F10
/// all provide viewport coordinates, also when the trigger is inside a scroll area.
pub fn context_trigger(
  node: glui.Node(msg),
  open: fn(Int, Int) -> msg,
  ignore: msg,
) -> glui.Node(msg) {
  glui.listen(node, "context_menu", False, fn(data) {
    case string.split(data, ",") {
      [x, y] ->
        case int.parse(x), int.parse(y) {
          Ok(x), Ok(y) -> #(open(x, y), True)
          _, _ -> #(ignore, False)
        }
      _ -> #(ignore, False)
    }
  })
}

/// Store `update.state` and return this effect from your update function.
/// `on_action` can be the same callback passed to `window.on_menu`.
pub fn menu_bar_effect(
  update: navigation.MenuBarUpdate,
  on_action: fn(String) -> msg,
) -> effect.Effect(msg) {
  case update.action {
    navigation.Focus(id) -> effect.focus(id)
    navigation.Activate(id) ->
      effect.batch([
        effect.focus(update.state.return_id),
        effect.send(on_action(id)),
      ])
    navigation.Dismiss -> effect.focus(update.state.return_id)
    navigation.Ignore -> effect.none()
  }
}

/// Controlled in-window menu. Route global F10/Alt to `navigation.menu_bar_key`
/// with `subscription.keys`; focused triggers and items handle keys directly.
pub fn menu_bar(
  menus: List(window.Menu),
  state: navigation.MenuBarState,
  change: fn(navigation.MenuBarUpdate) -> msg,
) -> glui.Node(msg) {
  menu_bar_localized(i18n.english(), menus, state, change)
}

pub fn menu_bar_localized(
  labels: i18n.Labels,
  menus: List(window.Menu),
  state: navigation.MenuBarState,
  change: fn(navigation.MenuBarUpdate) -> msg,
) -> glui.Node(msg) {
  let dismiss = change(navigation.close_bar(state, navigation.Dismiss))
  let triggers =
    list.index_map(menus, fn(section, index) {
      let active = state.active == Some(index)
      let expanded = active && state.open
      let click = case expanded {
        True -> dismiss
        False -> change(navigation.open_menu(state, index, section))
      }
      let trigger =
        c.compact_button(
          navigation.trigger_id(state, index),
          section.label,
          c.Quiet,
          False,
          click,
        )
        |> glui.role("menuitem")
        |> glui.attr("a11y_expanded", disclosure.expanded(expanded))
        |> glui.tab_index(
          case active || { state.active == None && index == 0 } {
            True -> 0
            False -> -1
          },
        )
      case active, state.open {
        True, _ -> trigger |> glui.style([s.bg_token("selection")])
        False, True ->
          trigger
          |> glui.on("pointer_enter", fn(_) {
            change(navigation.menu_bar_hover(state, index, section))
          })
        _, _ -> trigger
      }
    })
    |> c.row
    |> glui.style([s.gap(0)])
  // Float the triggers above the full-window shield while open, so another
  // trigger can receive pointer_enter. The thin rail keeps their origin fixed.
  let rail =
    glui.column([]) |> glui.id(state.id <> "-rail") |> glui.style([s.h_px(1)])
  let layers = case state.active, state.open {
    Some(index), True ->
      case list.drop(menus, index) {
        [section, ..] -> {
          let origin = Placement(Bottom, Start, 0, 0, False, False)
          let backdrop =
            glui.column([])
            |> glui.attr("anchor_backdrop", "true")
            |> glui.tab_index(-1)
            |> glui.on("click", fn(_) { dismiss })
            |> anchor_parent(origin)
          let items =
            list.map(section.items, fn(item) {
              let click = case item.enabled {
                True ->
                  change(navigation.close_bar(
                    state,
                    navigation.Activate(item.id),
                  ))
                False ->
                  change(navigation.MenuBarUpdate(state, navigation.Ignore))
              }
              let button =
                c.compact_button(
                  navigation.item_id(state, item.id),
                  item.label,
                  c.Quiet,
                  !item.enabled,
                  click,
                )
                |> glui.role("menuitem")
                |> glui.tab_index(-1)
                |> glui.style([s.align_left(), s.truncate()])
              case state.highlighted == Some(item.id) && item.enabled {
                True -> button |> glui.style([s.bg_token("selection")])
                False -> button
              }
            })
          let panel =
            c.column(items)
            |> glui.role("menu")
            |> glui.label(section.label)
            |> glui.style([
              s.w_px(208),
              s.scroll(),
              s.p(1),
              s.gap(1),
              s.bg_token("elevated"),
              s.rounded_px(10),
              s.border_px_token(1, "border_subtle"),
              s.shadow_md(),
              s.shadow_md_contact(),
            ])
            |> anchor_to(
              navigation.trigger_id(state, index),
              Placement(Bottom, Start, 4, 4, True, True),
            )
          [backdrop, anchor_to(triggers, state.id <> "-rail", origin), panel]
        }
        [] -> [triggers]
      }
    _, _ -> [triggers]
  }
  glui.column([rail, ..layers])
  |> glui.style([s.h_px(33), s.w_percent(100), s.stretch()])
  |> glui.id(state.id)
  |> glui.role("menubar")
  |> glui.label(labels.menu_bar)
  |> glui.listen("key_down", False, fn(key) {
    let current = case state.active == None && !navigation.activate_key(key) {
      True -> navigation.MenuBarState(..state, active: Some(0))
      False -> state
    }
    let update = navigation.menu_bar_key(current, menus, key)
    case update.action {
      navigation.Ignore -> #(
        change(navigation.MenuBarUpdate(state, navigation.Ignore)),
        False,
      )
      _ -> #(change(update), True)
    }
  })
}

/// A dropdown menu anchored to a trigger. Arrow keys and Home/End move between
/// enabled actions; Enter/Space activate an action, and Escape/Tab close the menu.
pub fn dropdown_menu(
  viewport: Viewport,
  anchor: Rect,
  surface: Surface,
  dismiss: Dismiss(msg),
  items: List(c.Choice(value)),
  focus: fn(String) -> msg,
  choose: fn(value) -> msg,
) -> glui.Node(msg) {
  dropdown_menu_localized(
    i18n.english(),
    viewport,
    anchor,
    surface,
    dismiss,
    items,
    focus,
    choose,
  )
}

pub fn dropdown_menu_localized(
  labels: i18n.Labels,
  viewport: Viewport,
  anchor: Rect,
  surface: Surface,
  dismiss: Dismiss(msg),
  items: List(c.Choice(value)),
  focus: fn(String) -> msg,
  choose: fn(value) -> msg,
) -> glui.Node(msg) {
  menu(
    labels,
    Fixed(viewport, Below(anchor)),
    surface,
    dismiss,
    items,
    focus,
    choose,
  )
}

/// Like `dropdown_menu`, but the host measures and tracks the trigger.
pub fn anchored_dropdown_menu(
  anchor_id: String,
  placement: Placement,
  surface: Surface,
  dismiss: Dismiss(msg),
  items: List(c.Choice(value)),
  focus: fn(String) -> msg,
  choose: fn(value) -> msg,
) -> glui.Node(msg) {
  anchored_dropdown_menu_localized(
    i18n.english(),
    anchor_id,
    placement,
    surface,
    dismiss,
    items,
    focus,
    choose,
  )
}

pub fn anchored_dropdown_menu_localized(
  labels: i18n.Labels,
  anchor_id: String,
  placement: Placement,
  surface: Surface,
  dismiss: Dismiss(msg),
  items: List(c.Choice(value)),
  focus: fn(String) -> msg,
  choose: fn(value) -> msg,
) -> glui.Node(msg) {
  menu(
    labels,
    Anchored(anchor_id, placement),
    surface,
    dismiss,
    items,
    focus,
    choose,
  )
}

/// A context menu at the point received by `context_trigger`.
pub fn context_menu(
  viewport: Viewport,
  x: Int,
  y: Int,
  surface: Surface,
  dismiss: Dismiss(msg),
  items: List(c.Choice(value)),
  focus: fn(String) -> msg,
  choose: fn(value) -> msg,
) -> glui.Node(msg) {
  context_menu_localized(
    i18n.english(),
    viewport,
    x,
    y,
    surface,
    dismiss,
    items,
    focus,
    choose,
  )
}

pub fn context_menu_localized(
  labels: i18n.Labels,
  viewport: Viewport,
  x: Int,
  y: Int,
  surface: Surface,
  dismiss: Dismiss(msg),
  items: List(c.Choice(value)),
  focus: fn(String) -> msg,
  choose: fn(value) -> msg,
) -> glui.Node(msg) {
  menu(
    labels,
    Fixed(viewport, At(x, y)),
    surface,
    dismiss,
    items,
    focus,
    choose,
  )
}

/// Focus the first enabled item, the menu itself if all are disabled, or
/// the close control if no items are present.
/// Pass it to `effect.focus` when opening the menu.
pub fn menu_focus(surface: Surface, items: List(c.Choice(value))) -> String {
  case choices.step(items, None, "Home") {
    Some(id) -> menu_item_id(surface, id)
    None ->
      case items {
        [] -> close_id(surface)
        _ -> surface.id
      }
  }
}

/// The accessible close control's stable ID for any surface.
pub fn close_id(surface: Surface) -> String {
  surface.id <> "-close"
}

fn menu_item_id(surface: Surface, id: String) -> String {
  surface.id <> "-item-" <> id
}

fn menu(
  labels: i18n.Labels,
  location: Location,
  surface: Surface,
  dismiss: Dismiss(msg),
  items: List(c.Choice(value)),
  focus: fn(String) -> msg,
  choose: fn(value) -> msg,
) -> glui.Node(msg) {
  let actions =
    list.map(items, fn(item) {
      c.compact_button(
        menu_item_id(surface, item.id),
        item.label,
        c.Quiet,
        item.disabled,
        choose(item.value),
      )
      |> glui.role("menuitem")
      |> glui.style([s.align_left(), s.truncate()])
      |> glui.listen("key_down", False, fn(key) {
        case navigation.key(items, Some(item.id), key) {
          navigation.Focus(id) -> #(focus(menu_item_id(surface, id)), True)
          navigation.Activate(value) -> #(choose(value), True)
          navigation.Dismiss -> #(dismiss.escape, True)
          navigation.Ignore -> #(dismiss.ignore, False)
        }
      })
    })
  floating(labels, location, surface, disclosure.Menu, dismiss, actions)
}

/// A searchable modal action picker. Use `palette_input_id` for initial focus.
/// Enter commits the highlighted action; arrow keys change the highlight.
pub fn command_palette(
  viewport: Viewport,
  surface: Surface,
  dismiss: Dismiss(msg),
  hint: String,
  empty: String,
  state: forms.Lookup,
  actions: List(c.Choice(value)),
  lookup_actions: forms.LookupActions(value, msg),
) -> glui.Node(msg) {
  command_palette_localized(
    i18n.english(),
    viewport,
    surface,
    dismiss,
    hint,
    empty,
    state,
    actions,
    lookup_actions,
  )
}

pub fn command_palette_localized(
  labels: i18n.Labels,
  viewport: Viewport,
  surface: Surface,
  dismiss: Dismiss(msg),
  hint: String,
  empty: String,
  state: forms.Lookup,
  actions: List(c.Choice(value)),
  lookup_actions: forms.LookupActions(value, msg),
) -> glui.Node(msg) {
  let input =
    forms.combo_box_localized(
      labels,
      palette_input_id(surface),
      surface.title,
      hint,
      empty,
      state,
      actions,
      lookup_actions,
      invalid: False,
    )
  floating(labels, Fixed(viewport, Center), surface, disclosure.Modal, dismiss, [
    input,
  ])
}

/// The command palette's search control ID.
pub fn palette_input_id(surface: Surface) -> String {
  surface.id <> "-query"
}

fn floating(
  labels: i18n.Labels,
  location: Location,
  surface: Surface,
  kind: disclosure.Surface,
  dismiss: Dismiss(msg),
  body: List(glui.Node(msg)),
) -> glui.Node(msg) {
  let menu = kind == disclosure.Menu
  let modal = kind == disclosure.Modal
  let height = case menu && body != [] {
    True -> int.min(surface.height, 6 + 36 * list.length(body))
    False -> surface.height
  }
  let backdrop =
    c.box([])
    |> glui.id(surface.id <> "-outside")
    |> glui.attr("cursor", "default")
  let backdrop = case dismiss.outside {
    Some(message) ->
      backdrop |> glui.tab_index(-1) |> glui.on("click", fn(_) { message })
    None -> backdrop
  }
  let backdrop = case modal {
    True -> backdrop |> glui.style([s.bg_token("scrim")])
    False -> backdrop
  }
  let children = case menu && body != [] {
    True -> body
    False -> {
      let header =
        c.row([
          c.heading(surface.title, 3)
            |> glui.style([s.grow(), s.min_w(0), s.truncate()]),
          c.icon_button(
            close_id(surface),
            "close",
            i18n.format(labels.close_surface, [#("title", surface.title)]),
            False,
            dismiss.escape,
          ),
        ])
        |> glui.style(case modal {
          True -> [
            s.padding(0, 0, 8, 0),
            s.border_bottom_token(-1, "border_subtle"),
          ]
          False -> [s.gap(1)]
        })
      [header, ..body]
    }
  }
  let chrome = case location {
    Fixed(_, RightEdge) -> [
      s.rounded_left(14),
      s.border_left_token(1, "border_subtle"),
      s.shadow_lg(),
      s.shadow_lg_contact(),
      s.p(5),
      s.gap(3),
    ]
    Fixed(_, Center) -> [
      s.rounded_px(14),
      s.border_px_token(1, "border_subtle"),
      s.shadow_lg(),
      s.shadow_lg_contact(),
      s.p(4),
      s.gap(2),
    ]
    _ -> [
      s.rounded_px(10),
      s.border_px_token(1, "border_subtle"),
      s.shadow_md(),
      s.shadow_md_contact(),
      ..case menu {
        True -> [s.p(1), s.gap(1)]
        False -> [s.p(3), s.gap(2)]
      }
    ]
  }
  let panel =
    c.column(children)
    |> glui.id(surface.id)
    |> glui.role(disclosure.role(kind))
    |> glui.label(surface.title)
    |> glui.scope(surface.id)
    |> glui.tab_index(-1)
    |> glui.listen("key_down", False, fn(key) {
      case disclosure.transition(kind, True, disclosure.Key(key)) {
        False -> #(dismiss.escape, True)
        True -> #(dismiss.ignore, False)
      }
    })
    |> glui.style([s.scroll(), s.bg_token("elevated"), ..chrome])
  case location {
    Fixed(viewport, position) -> {
      let rect = place(viewport, position, surface.width, height)
      let fill = [s.absolute(), s.inset(0, 0, 0, 0)]
      c.stack([
        glui.style(backdrop, fill),
        glui.style(panel, [
          s.absolute(),
          s.left(rect.x),
          s.top(rect.y),
          s.w_px(rect.width),
          s.h_px(rect.height),
        ]),
      ])
      |> glui.modal(modal)
      |> glui.style(fill)
    }
    Anchored(id, placement) -> {
      let panel =
        panel
        |> glui.style([
          s.w_px(int.max(0, surface.width)),
          s.h_px(int.max(0, height)),
        ])
        |> anchor_to(id, placement)
      case dismiss.outside {
        None -> panel
        Some(_) ->
          c.stack([
            backdrop
              |> glui.attr("anchor_backdrop", "true")
              |> anchor_to(id, placement),
            panel,
          ])
          |> glui.style([s.absolute(), s.w_px(0), s.h_px(0)])
      }
    }
  }
}
