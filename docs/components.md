# Build and migrate Glui components

Choose behavior and appearance separately. [Core `glui`](../packages/glui/src/) supplies nodes, styles, and data helpers. Its [headless primitives](../packages/glui/src/glui/headless/) add interaction without choosing visuals. The optional [glui_shadcn](../packages/glui_shadcn/src/glui_shadcn/) package renders those behaviors with semantic tokens, theme presets, typed variants, and style slots.

## Add the packages

For an app next to `packages/`, add these entries to `gleam.toml` as in the [examples](../examples/gleam.toml). Omit `glui_shadcn` if you draw every control yourself.

```toml
[dependencies]
glui = { path = "../packages/glui" }
glui_shadcn = { path = "../packages/glui_shadcn" }
```

## Choose who owns state

**Direct controlled callbacks** are enough for `checkbox`, `switch`, `radio_group`, `tabs`, `slider`, and `accordion`. Pass the current value and a message constructor to the control. For example, `checkbox.checkbox("alerts", "Alerts", model.alerts, False, SetAlerts)` sends `SetAlerts(Bool)` to your `update`. Store the new value in the model. No UI store is required.

**A. Standalone TEA** works well for one independent [select](../packages/glui/src/glui/headless/select.gleam). Keep its interaction state separate from the selected value:

1. Initialize `model.picker` with `select.init()` and wrap events in `Picker(select.Event)`.
2. In `update`, unpack `select.update(model.picker, event, config)` as `#(next, intent, fx)`. Store `next`, apply `select.Selected(id)` to the application value, and return `effect.map(fx, Picker)` with the updated model.
3. In `view`, use `select.connect(model.picker, config, Picker)` to get the parts. Build `config` from the current items and selected value in both functions. Pass the parts to [`glui_shadcn/select`](../packages/glui_shadcn/src/glui_shadcn/select.gleam) or decorate your own nodes (see [`examples/src/showcase/menus.gleam`](../examples/src/showcase/menus.gleam) for wiring `select` parts to styled components).

**B. Domain-scoped TEA** uses [`glui/headless/ui`](../packages/glui/src/glui/headless/ui.gleam) when controls coordinate layers or tooltip timing. Give each domain (such as editor and sidebar) its own `ui.State(Key)` initialized with `ui.init()`. Use a stable key per control.

- In `update`, call `ui.update(model.editor_ui, event, resolve)`. Resolve each key against the current model, returning, for example, `Some(ui.SelectConfig(config, None))` for a top-level select. Store the returned state and handle keyed intents such as `ui.Selected(Format, id)`.
- Map effects back to the domain message and scope timers separately, for example `effect.scope("editor", effect.map(fx, EditorUi))`.
- In `view`, `ui.select(model.editor_ui, Format, config, EditorUi)` produces the same parts as standalone `select.connect`. See [`examples/src/showcase/state.gleam`](../examples/src/showcase/state.gleam) and [`examples/src/showcase/menus.gleam`](../examples/src/showcase/menus.gleam).

## Customize visuals

**Part decorators** transform a node into a control part without adding styles. For example, bind `let decorate = checkbox.root_bool("alerts", model.alerts, False, SetAlerts)` from [`glui/headless/checkbox`](../packages/glui/src/glui/headless/checkbox.gleam), then call `decorate(node)` on your labeled control. For composite controls, decorate the trigger, content, and items so keyboard navigation, focus handling, and accessibility semantics stay connected. Supply visible focus and selected states yourself.

**Typed slots** keep the preset layout and behavior. With [`glui_shadcn/checkbox`](../packages/glui_shadcn/src/glui_shadcn/checkbox.gleam) imported as `checkbox` and `glui/style` as `s`, pass `checkbox.Styles(..checkbox.styles(), label: [s.bold()])` as the last argument to `checkbox.checkbox_with`. Only the label changes; the root, indicator, and icon keep their defaults.

## Keep keyed rows reactive

Build parts outside the row renderer. Pass `select.rows(parts)` or `menu.rows(parts)` to `glui.keyed_list_by` with `fn(row) { row.item.id }` as the key function. Render from the row's item, flags, and decorator, as in the [styled select](../packages/glui_shadcn/src/glui_shadcn/select.gleam).

Never capture the full `ui.State` inside a keyed row. A change to any captured input can reschedule every active row, even when the list is unchanged. See [Compile-Time Reactivity](reactivity.md).

## Declarative motion and exit presence

Most UI transitions do not need frame-by-frame animation state in your `Model`. `glui/style` and `glui/motion` drive animations directly inside the runtime while respecting `prefers-reduced-motion`:

- **Property transitions & keyframes**: Attach `s.transition` / `s.transition_delay` for state changes, `s.animate` for keyframe loops (such as skeleton pulses), and `glui_shadcn`'s built-in interactive defaults (see [`examples/src/motion.gleam`](../examples/src/motion.gleam)).
- **Layout & keyed-list FLIP**: Use `s.flip(over: ...)` on `glui.keyed_list` / `keyed_list_by` rows for smooth reordering ([`examples/src/motion_flip.gleam`](../examples/src/motion_flip.gleam)), and `s.reveal` / `s.collapse` for disclosure and accordion motion ([`examples/src/motion_layout.gleam`](../examples/src/motion_layout.gleam)).
- **Animated overlay exits**: Set `exit: presence.AfterMotion` on headless `dialog`, `popover`, `select`, `menu`, `combobox`, or `tooltip` configs and pair with `s.enter_from` / `s.exit_to` (or `glui_shadcn` `dialog.animated_content` / `popover.animated_content`) so overlays stay mounted until exit animations finish ([`examples/src/motion_overlays.gleam`](../examples/src/motion_overlays.gleam)).
- **Manual canvas/physics tracks**: When driving custom vector canvas physics with `glui/motion` `Track` values (as in [`examples/src/canvas.gleam`](../examples/src/canvas.gleam)), keep track state in separate model fields so per-frame updates do not invalidate unrelated controls.

## Migration from removed modules

Split each old import by responsibility rather than replacing the prefix wholesale.

| Removed module | Core or headless replacement | Styled replacement |
| --- | --- | --- |
| `glui/components` | `glui/headless/checkbox`, `glui/headless/slider`, and other control primitives | `glui_shadcn/button`, `glui_shadcn/input`, `glui_shadcn/checkbox`, `glui_shadcn/slider` |
| `glui/overlay` | `glui/anchor` for placement; `glui/headless/popover`, `glui/headless/select`, or `glui/headless/menu` for interaction | `glui_shadcn/popover`, `glui_shadcn/select`, `glui_shadcn/dropdown_menu` |
| `glui/forms` | `glui/validation`, `glui/rows`, `glui/date`, `glui/time`, `glui/color` | `glui_shadcn/field`, `glui_shadcn/date_picker`, `glui_shadcn/time_picker`, `glui_shadcn/color_picker` |
