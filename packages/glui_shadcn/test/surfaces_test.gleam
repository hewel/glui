import base_test
import gleam/list
import gleam/option.{None, Some}
import gleam/string
import glui.{
  type Node, Attribute, Column, Decorated, Handle, OnClick, Row, Styled,
}
import glui/headless/dialog as h_dialog
import glui/headless/disclosure
import glui/headless/popover as h_popover
import glui/headless/presence
import glui/headless/toast as h_toast
import glui/headless/tooltip as h_tooltip
import glui/motion as m
import glui/style as s
import glui_shadcn/alert_dialog
import glui_shadcn/dialog
import glui_shadcn/hover_card
import glui_shadcn/popover
import glui_shadcn/sheet
import glui_shadcn/toast
import glui_shadcn/tokens as t
import glui_shadcn/tooltip

pub fn run() {
  tooltips()
  popovers()
  dialogs()
  sheets()
  toasts()
}

fn identity(value: a) -> a {
  value
}

fn attr(node: Node(msg), name: String) -> String {
  case node {
    Decorated(_, Attribute(key, value)) if key == name -> value
    glui.WithLifecycle(child, _)
    | Decorated(child, _)
    | Handle(child, _, _, _)
    | Styled(child, _)
    | OnClick(child, _) -> attr(child, name)
    _ -> panic as { "Missing attribute: " <> name }
  }
}

fn children(node: Node(msg)) -> List(Node(msg)) {
  case node {
    glui.WithLifecycle(child, _)
    | Decorated(child, _)
    | Handle(child, _, _, _)
    | Styled(child, _) -> children(child)
    Column(nodes) | Row(nodes) -> nodes
    glui.Keyed(entries) -> list.map(entries, fn(entry) { entry.1() })
    _ -> panic as "Expected a container"
  }
}

fn has_style(node: Node(msg), style: s.Style) -> Bool {
  case node {
    glui.WithLifecycle(child, _)
    | Decorated(child, _)
    | Handle(child, _, _, _) -> has_style(child, style)
    Styled(child, styles) ->
      list.contains(styles, style) || has_style(child, style)
    _ -> False
  }
}

fn tooltips() {
  let config =
    h_tooltip.Config(..h_tooltip.config("hint"), exit: presence.AfterMotion)
  let initial = h_tooltip.init()
  let #(open, _) =
    h_tooltip.update(initial, h_tooltip.Focus, h_tooltip.timing(), config.exit)
  let #(exit, _) =
    h_tooltip.update(open, h_tooltip.Escape, h_tooltip.timing(), config.exit)
  let trigger = glui.button("Help") |> glui.described_by(["existing"])
  let renderers = [
    fn(parts) { tooltip.text(parts, trigger, "Help text") },
    fn(parts) { hover_card.attach(parts, trigger, [glui.text("Details")]) },
  ]
  list.each(renderers, fn(render) {
    let assert [closed] =
      children(render(h_tooltip.connect(initial, config, identity)))
    assert attr(closed, "a11y_described_by") == "existing"
    let assert [button, bubble] =
      children(render(h_tooltip.connect(open, config, identity)))
    assert attr(bubble, "role") == "tooltip"
    assert attr(button, "a11y_described_by") == attr(bubble, "id")
    assert has_style(bubble, s.transform_origin(s.AnchorOrigin))
    let assert [_, exiting] =
      children(render(h_tooltip.connect(exit, config, identity)))
    assert attr(exiting, "inert") == "true"
  })
}

fn popovers() {
  let config =
    h_popover.Config(..h_popover.config("options"), exit: presence.AfterMotion)
  let render = fn(state) {
    popover.popover(
      h_popover.connect(state, config, identity),
      glui.button("Options"),
      [glui.text("Sort")],
    )
  }
  let assert [_] = children(render(h_popover.init(False)))
  let open = h_popover.init(True)
  let assert [button, panel] = children(render(open))
  assert attr(panel, "role") == "dialog"
  assert attr(panel, "layer") == "non_modal"
  assert string.ends_with(attr(panel, "anchor"), "id:" <> attr(button, "id"))
  let #(exit, _, _) = h_popover.update(open, h_popover.Toggle, config)
  let assert [_, exiting] = children(render(exit))
  assert attr(exiting, "inert") == "true"
  let animated =
    popover.animated_content(h_popover.connect(exit, config, identity), [
      glui.text("Sort"),
    ])
  let assert glui.WithLifecycle(_, glui.Leaving(1, _, complete)) = animated
  assert complete(1) == h_popover.ExitFinished(1)
  assert attr(animated, "anchor") == attr(panel, "anchor")
  assert has_style(animated, s.transform_origin(s.AnchorOrigin))
  assert has_style(
    animated,
    s.exit_to([m.opacity(0), m.scale(98)], over: t.exit),
  )
  assert has_style(panel, s.transform_origin(s.AnchorOrigin))
  assert has_style(panel, s.exit_to([m.opacity(0), m.scale(98)], over: t.exit))
  let #(closed, _, _) =
    h_popover.update(exit, h_popover.ExitFinished(1), config)
  let assert [_] = children(render(closed))
  Nil
}

fn modal(root: Node(msg), role: String) -> Node(msg) {
  let assert [panel] = children(root)
  assert attr(panel, "role") == role
  assert attr(panel, "layer") == "modal"
  let assert [header, ..] = children(panel)
  let assert [title, description] = children(header)
  assert has_style(panel, s.stretch())
  assert has_style(panel, s.start())
  assert has_style(header, s.padding(0, 32, 0, 0))
  assert has_style(header, s.start())
  assert has_style(title, s.align_left())
  assert has_style(description, s.align_left())
  assert attr(panel, "a11y_labelled_by") == attr(title, "id")
  assert attr(panel, "a11y_described_by") == attr(description, "id")
  assert attr(title, "id") != attr(description, "id")
  panel
}

fn dialogs() {
  let change = fn(open, reason) { #(open, reason) }
  let parts =
    h_dialog.connect_controlled(True, h_dialog.config("editor"), change)
  let root =
    dialog.content(parts, [
      dialog.header([
        dialog.title(parts, "Edit"),
        dialog.description(parts, "Edit profile"),
      ]),
    ])
  let panel = modal(root, "dialog")
  base_test.assert_corners(panel, [s.corners_continuous()])
  let slots = dialog.Styles(..dialog.styles(), content: [s.corners_round()])
  let assert [custom] = children(dialog.content_with(parts, [], slots))
  base_test.assert_corners(custom, [s.corners_continuous(), s.corners_round()])
  let assert [_, Handle(_, "click", _, close)] = children(panel)
  assert close("") == #(#(False, disclosure.Trigger), True)
  let alert =
    h_dialog.connect_controlled(True, h_dialog.alert_config("confirm"), change)
  let alert_root =
    alert_dialog.content(alert, [
      alert_dialog.header([
        alert_dialog.title(alert, "Delete?"),
        alert_dialog.description(alert, "This cannot be undone."),
      ]),
      alert_dialog.footer([
        alert_dialog.cancel(alert, "Cancel"),
        alert_dialog.action("Delete", #(False, disclosure.Trigger)),
      ]),
    ])
  let alert_panel = modal(alert_root, "alertdialog")
  assert attr(alert_panel, "outside_pointer") == "ignore"
  let assert [_, footer] = children(alert_panel)
  let assert [Handle(_, "click", _, cancel), _] = children(footer)
  assert cancel("") == #(#(False, disclosure.Trigger), True)
  let config =
    h_dialog.Config(..h_dialog.config("exit"), exit: presence.AfterMotion)
  let #(exit, _, _) =
    h_dialog.update(h_dialog.init(True), h_dialog.Toggle, config)
  let assert [exiting] =
    children(dialog.content(h_dialog.connect(exit, config, identity), []))
  assert attr(exiting, "inert") == "true"
  let animated =
    dialog.animated_content(h_dialog.connect(exit, config, identity), [])
  let assert glui.WithLifecycle(_, glui.Leaving(1, _, complete)) = animated
  assert complete(1) == h_dialog.ExitFinished(1)
  assert has_style(animated, s.exit_to([m.opacity(0)], over: t.exit))
  let assert [body] = children(animated)
  assert has_style(body, s.transform_origin(s.OriginPercent(50, 50)))
  assert has_style(body, s.enter_from([m.scale(96)], over: t.enter))
  assert has_style(root, s.exit_to([m.opacity(0)], over: t.exit))
  assert has_style(panel, s.transform_origin(s.OriginPercent(50, 50)))
  assert has_style(panel, s.enter_from([m.scale(96)], over: t.enter))
  assert has_style(alert_root, s.exit_to([m.opacity(0)], over: t.exit))
  assert has_style(alert_panel, s.enter_from([m.scale(96)], over: t.enter))
  let closed = h_dialog.connect_controlled(False, config, change)
  let assert Column([]) = dialog.content(closed, [])
  Nil
}

fn sheets() {
  let parts =
    h_dialog.connect(h_dialog.init(True), h_dialog.config("drawer"), identity)
  let header =
    sheet.header([
      sheet.title(parts, "Filters"),
      sheet.description(parts, "Select filters"),
    ])
  list.each(
    [
      #(
        sheet.Left,
        s.items_start(),
        s.h_percent(100),
        m.translate_inline_percent(-100),
      ),
      #(
        sheet.Right,
        s.items_end(),
        s.h_percent(100),
        m.translate_inline_percent(100),
      ),
      #(sheet.Top, s.start(), s.w_percent(100), m.translate_percent(0, -100)),
      #(sheet.Bottom, s.end(), s.w_percent(100), m.translate_percent(0, 100)),
    ],
    fn(sample) {
      let #(side, alignment, extent, offset) = sample
      let root = sheet.content(parts, side, [header])
      let panel = modal(root, "dialog")
      assert has_style(root, alignment)
      assert has_style(root, s.enter_from([m.opacity(0)], over: t.enter))
      assert has_style(panel, extent)
      assert has_style(panel, s.enter_from([offset], over: t.enter))
      assert has_style(panel, s.exit_to([offset], over: t.exit))
    },
  )
}

fn toasts() {
  let saved = toast.ToastData("Saved", None, toast.Success)
  let error = toast.ToastData("Failed", Some("Try again"), toast.Destructive)
  let #(one, _) =
    h_toast.update(
      h_toast.init(2),
      h_toast.Push("saved", saved, h_toast.Polite, None),
    )
  let #(two, _) =
    h_toast.update(one, h_toast.Push("failed", error, h_toast.Assertive, None))
  let #(state, _) =
    h_toast.update(two, h_toast.Push("queued", saved, h_toast.Polite, None))
  let render = fn(queue) {
    toast.toaster("notifications", "Notifications", queue, identity)
  }
  let region = render(state)
  assert attr(region, "role") == "region"
  assert attr(region, "a11y_live") == "polite"
  assert has_style(region, s.flip(over: t.toggle))
  let assert [status, alert] = children(region)
  assert has_style(
    status,
    s.enter_from([m.opacity(0), m.translate(0, 12), m.scale(98)], over: t.enter),
  )
  assert attr(status, "role") == "status"
  assert attr(alert, "role") == "alert"
  let assert [summary, OnClick(close, dismiss)] = children(status)
  assert attr(close, "label") == "Dismiss"
  let assert [Styled(glui.Text("Saved"), _)] = children(summary)
  let assert [details, _] = children(alert)
  assert has_style(alert, s.items_start())
  assert has_style(alert, s.start())
  assert has_style(details, s.stretch())
  assert has_style(details, s.start())
  assert has_style(details, s.min_w(0))
  list.each(children(details), fn(line) {
    assert has_style(line, s.align_left())
    assert has_style(line, s.text_wrap())
  })
  let assert [Styled(glui.Text("Failed"), _), Styled(glui.Text("Try again"), _)] =
    children(details)
  assert dismiss == h_toast.Dismiss("saved")
  let #(remaining, _) = h_toast.update(state, dismiss)
  let assert [first, promoted] = children(render(remaining))
  assert attr(first, "id") == "failed"
  assert attr(promoted, "id") == "queued"
  let #(custom, _) =
    h_toast.update(
      h_toast.init(1),
      h_toast.Push("custom", "Uploaded", h_toast.Polite, None),
    )
  let custom_region =
    toast.toaster_with(
      "uploads",
      "Uploads",
      custom,
      identity,
      fn(entry) { toast.ToastData(entry.data, None, toast.Info) },
      toast.styles(),
    )
  let assert [item] = children(custom_region)
  let assert [copy, _] = children(item)
  let assert [Styled(glui.Text("Uploaded"), _)] = children(copy)
  Nil
}
