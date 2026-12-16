import gleam/function.{identity}
import gleam/list
import gleam/option.{None, Some}
import glui
import glui/anchor
import glui/effect
import glui/headless/dialog
import glui/headless/disclosure as d
import glui/headless/layer
import glui/headless/popover as p
import glui/headless/toast
import glui/headless/tooltip as t

pub fn run() {
  layers()
  tooltips()
  groups()
  popovers()
  dialogs()
  toasts()
}

fn attr(node: glui.Node(msg), key: String) {
  case node {
    glui.Decorated(_, glui.Attribute(name, value)) if name == key -> Some(value)
    glui.Decorated(child, _) | glui.Handle(child, _, _, _) -> attr(child, key)
    _ -> None
  }
}

fn fire(node: glui.Node(msg), event: String) {
  case node {
    glui.Handle(_, name, False, handle) if name == event -> Some(handle(""))
    glui.Decorated(child, _) | glui.Handle(child, _, _, _) -> fire(child, event)
    _ -> None
  }
}

fn layers() {
  let c =
    layer.Config(
      ..layer.non_modal("panel"),
      parent: Some("outer"),
      trigger: Some("button"),
      inert: True,
    )
  let node = layer.root(c, identity)(glui.column([]))
  assert attr(node, "id") == Some("panel")
  assert attr(node, "layer") == Some("non_modal")
  assert attr(node, "layer_parent") == Some("outer")
  assert attr(node, "layer_trigger") == Some("button")
  assert attr(node, "outside_pointer") == Some("pass")
  assert attr(node, "focus_policy") == Some("restore")
  assert attr(node, "inert") == Some("true")
  assert fire(node, "pointer_down_outside") == Some(#(d.OutsidePointer, False))
  assert fire(node, "focus_outside") == Some(#(d.OutsideFocus, False))
  assert fire(node, "layer_escape") == Some(#(d.Escape, True))
  let modal =
    layer.root_with_cancel(layer.modal("alert"), fn(r) { #(r, True) })(
      glui.column([]),
    )
  assert attr(modal, "layer_parent") == None
  assert fire(modal, "pointer_down_outside") == Some(#(d.OutsidePointer, True))
}

fn tooltips() {
  let step = fn(s, e) { t.update(s, e, t.timing(), False) }
  let #(pending, fx) = step(t.init(), t.PointerEnter)
  assert fx == effect.named("tooltip-delay", effect.after(500, t.OpenTimer(1)))
  let #(left, cancel) = step(pending, t.PointerLeave)
  assert cancel == effect.cancel("tooltip-delay")
  let #(again, _) = step(left, t.PointerEnter)
  assert step(again, t.OpenTimer(1)) == #(again, effect.none())
  let #(shown, _) = step(again, t.OpenTimer(3))
  assert t.is_open(shown)
  let #(leaving, fx) = step(shown, t.PointerLeave)
  assert fx == effect.named("tooltip-delay", effect.after(150, t.CloseTimer(4)))
  let parts = t.connect(shown, t.config("help"), identity)
  let trigger =
    t.trigger(parts)(glui.on(glui.text("help"), "click", fn(_) { t.Focus }))
  let content = t.content(parts)(glui.text("hint"))
  assert fire(trigger, "click") == Some(#(t.Focus, False))
  assert fire(trigger, "key_down:Escape") == Some(#(t.Escape, True))
  assert attr(trigger, "a11y_described_by") == attr(content, "id")
  assert attr(content, "role") == Some("tooltip")
  assert attr(content, "anchor")
    == Some("top,start,8,8,true,true,id:help-trigger")
  let placement =
    anchor.placement(anchor.Top) |> anchor.align(anchor.Center) |> anchor.gap(6)
  let config = t.Config("help", anchor.Parent, placement)
  let custom = t.content(t.connect(shown, config, identity))(glui.text("hint"))
  assert attr(custom, "anchor") == Some("top,center,6,8,true,true,parent")
  let assert Some(#(enter, False)) = fire(content, "pointer_enter")
  let #(over, _) = step(leaving, enter)
  assert step(over, t.CloseTimer(4)) == #(over, effect.none())
  let #(both, _) = step(over, t.Focus)
  assert t.is_open(step(both, t.Blur).0)
  assert t.is_open(step(both, t.PointerLeave).0)
  let #(exiting, _) = step(both, t.Escape)
  assert !t.is_open(exiting) && t.mounted(exiting) && t.inert(exiting)
  let #(hidden, _) = step(exiting, t.ExitFinished)
  assert !t.mounted(hidden)
  let #(focused, _) = step(hidden, t.PointerLeave)
  let #(suppressed, _) = step(focused, t.PointerEnter)
  assert !t.is_open(suppressed)
  let #(unfocused, _) = step(suppressed, t.Blur)
  let #(reset, _) = step(unfocused, t.PointerLeave)
  let #(open, _) = step(reset, t.Focus)
  assert t.is_open(open)
  assert !t.mounted(t.update(open, t.Escape, t.timing(), True).0)
}

fn groups() {
  let step = fn(g, e) { t.update_group(g, e, t.timing()).0 }
  let pending = step(t.group(), t.Enter("a"))
  assert t.active(pending) == None
  let a = step(pending, t.GroupOpenTimer("a", 1))
  assert t.group_is_open(a, "a")
  let leaving = step(a, t.Leave("a"))
  let b = step(leaving, t.Enter("b"))
  assert t.active(b) == Some("b")
  assert step(b, t.GroupCloseTimer("a", 2)) == b
  let warm = step(leaving, t.GroupCloseTimer("a", 2))
  assert t.active(warm) == None
  assert t.active(step(warm, t.Enter("b"))) == Some("b")
  let cold = step(warm, t.WarmupExpired(2))
  assert t.active(step(cold, t.Enter("b"))) == None
  let parts = t.connect_group(b, "b", t.config("second"), identity)
  assert fire(t.trigger(parts)(glui.text("b")), "focus")
    == Some(#(t.GroupFocus("b"), False))
  let forgotten = step(b, t.Forget("b"))
  assert t.active(forgotten) == None
  assert step(forgotten, t.GroupOpenTimer("b", 3)) == forgotten
}

fn popovers() {
  let placement =
    anchor.placement(anchor.Top) |> anchor.align(anchor.Center) |> anchor.gap(6)
  let c = p.Config(..p.config("menu"), placement: placement, exit_ms: 100)
  let assert #(open, p.Opened, _) = p.update(p.init(False), p.Open, c)
  let parts = p.connect(open, c, identity)
  let trigger = p.trigger(parts)(glui.text("show"))
  let panel = p.content(parts)(glui.column([]))
  assert attr(trigger, "a11y_expanded") == Some("true")
  assert attr(trigger, "a11y_controls") == Some("menu-content")
  assert attr(trigger, "a11y_has_popup") == Some("dialog")
  assert attr(panel, "anchor")
    == Some("top,center,6,8,true,true,id:menu-trigger")
  assert attr(panel, "layer_trigger") == attr(trigger, "id")
  assert attr(panel, "id") == attr(trigger, "a11y_controls")
  assert fire(panel, "focus_outside") == Some(#(p.Close(d.OutsideFocus), False))
  assert fire(p.close(parts)(glui.text("close")), "click")
    == Some(#(p.Close(d.Trigger), True))
  let assert Some(#(p.Toggle, True)) = fire(trigger, "click")
  let assert #(exiting, p.Closed(d.Trigger), fx) = p.update(open, p.Toggle, c)
  assert fx == effect.named("menu-exit", effect.after(100, p.ExitFinished))
  assert !p.is_open(exiting) && p.inert(exiting) && p.mounted(exiting)
  assert !p.mounted(p.update(exiting, p.ExitFinished, c).0)
  let assert #(again, p.Opened, cancel) = p.update(exiting, p.Toggle, c)
  assert cancel == effect.cancel("menu-exit")
  assert p.is_open(again) && !p.inert(again)
  assert p.update(again, p.ExitFinished, c)
    == #(again, p.NoIntent, effect.none())
  let assert #(closed, p.Closed(d.Escape), _) =
    p.update(again, p.Close(d.Escape), p.Config(..c, reduced_motion: True))
  assert !p.mounted(closed)
}

fn dialogs() {
  let c = dialog.config("edit")
  let parts =
    dialog.connect_controlled(True, c, fn(open, reason) { #(open, reason) })
  let panel = dialog.content(parts)(glui.column([]))
  assert attr(panel, "role") == Some("dialog")
  assert attr(panel, "layer") == Some("modal")
  assert attr(panel, "focus_policy") == Some("trap_restore")
  assert attr(panel, "outside_pointer") == Some("block")
  assert attr(panel, "a11y_labelled_by")
    == attr(dialog.title(parts)(glui.text("Edit")), "id")
  assert attr(panel, "a11y_described_by")
    == attr(dialog.description(parts)(glui.text("Details")), "id")
  assert attr(panel, "a11y_labelled_by") != attr(panel, "a11y_described_by")
  assert fire(panel, "layer_escape") == Some(#(#(False, d.Escape), True))
  assert fire(panel, "pointer_down_outside")
    == Some(#(#(False, d.OutsidePointer), False))
  assert fire(dialog.trigger(parts)(glui.text("show")), "click")
    == Some(#(#(True, d.Trigger), True))
  assert fire(dialog.close(parts)(glui.text("close")), "click")
    == Some(#(#(False, d.Trigger), True))
  let alert = dialog.alert_config("delete")
  let assert #(open, dialog.Opened, _) =
    dialog.update(dialog.init(False), dialog.Open, alert)
  let content =
    dialog.content(dialog.connect(open, alert, identity))(glui.column([]))
  assert attr(content, "role") == Some("alertdialog")
  assert attr(content, "outside_pointer") == Some("ignore")
  list.each(["layer_escape", "pointer_down_outside", "focus_outside"], fn(name) {
    assert fire(content, name) == None
  })
  list.each([d.Escape, d.OutsidePointer, d.OutsideFocus], fn(reason) {
    assert dialog.update(open, dialog.Close(reason), alert)
      == #(open, dialog.NoIntent, effect.none())
  })
  let assert #(closed, dialog.Closed(d.Trigger), _) =
    dialog.update(open, dialog.Close(d.Trigger), alert)
  assert !dialog.mounted(closed)
}

fn toasts() {
  let push = toast.Push("a", "saved", toast.Polite, Some(1000))
  let #(first, fx) = toast.update(toast.init(1), push)
  let timer = fn(g) {
    effect.scope(
      "toast-timers",
      effect.named("a", effect.after(1000, toast.Expire("a", g))),
    )
  }
  assert fx == timer(1)
  let #(paused, cancel) = toast.update(first, toast.Pause("a"))
  assert cancel == effect.scope("toast-timers", effect.cancel("a"))
  assert toast.update(paused, toast.Expire("a", 1)).0 == paused
  let #(resumed, fx) = toast.update(paused, toast.Resume("a"))
  assert fx == timer(2)
  assert toast.update(resumed, toast.Expire("a", 1)).0 == resumed
  assert toast.count(toast.update(resumed, toast.Expire("a", 2)).0) == 0
  let #(queued, fx) =
    toast.update(resumed, toast.Push("b", "failed", toast.Assertive, Some(500)))
  assert fx == effect.none()
  let assert [a, b] = toast.entries(queued)
  assert toast.visible(queued) == [a]
  let #(second, fx) = toast.update(queued, toast.Dismiss("a"))
  assert toast.visible(second) == [b]
  assert fx
    == effect.batch([
      cancel,
      effect.scope(
        "toast-timers",
        effect.named("b", effect.after(500, toast.Expire("b", 3))),
      ),
    ])
  let #(empty, fx) = toast.update(queued, toast.DismissAll)
  assert toast.count(empty) == 0
  assert fx == effect.cancel_scope("toast-timers")
  let #(reused, _) = toast.update(empty, push)
  assert toast.update(reused, toast.Expire("a", 2)).0 == reused
  let region = toast.region("messages", "Messages")(glui.column([]))
  assert attr(region, "role") == Some("region")
  assert attr(region, "a11y_live") == Some("polite")
  let item = fn(entry) {
    toast.item(entry, "pause", "resume")(glui.text(entry.data))
  }
  assert attr(item(a), "role") == Some("status")
  assert attr(item(a), "a11y_live") == Some("polite")
  assert attr(item(b), "role") == Some("alert")
  assert attr(item(b), "a11y_live") == Some("assertive")
  assert attr(item(b), "a11y_atomic") == Some("true")
  list.each(["focus", "pointer_enter"], fn(name) {
    assert fire(item(a), name) == Some(#("pause", False))
  })
  list.each(["blur", "pointer_leave"], fn(name) {
    assert fire(item(a), name) == Some(#("resume", False))
  })
}
