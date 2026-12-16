# Compile-Time Reactivity (GLUI v6)

Glui preserves the Elm programming model: `update` returns a new `Model` and `view` describes the interface with ordinary Gleam functions. You do not declare runtime signals, subscribe to observables, or maintain dependency arrays.

Instead, the compiler lowers recognizable UI structure into static templates (`SubTemplate` / `Site`) and compiles dynamic parts into **slots** (`Derived` computations and UI `Binding`s) with static model-field read sets. At runtime, Glui compares the previous and next models, recomputes only affected slots with value cutoffs, plans all updates atomically, and patches the scene in place.

## From Click to Patch

Take [`examples/src/counter.gleam`](../examples/src/counter.gleam) (styles omitted for brevity):

```gleam
pub fn view(model: Model) -> glui.Node(Msg) {
  glui.column([
    glui.text("计数器"),
    glui.text(int.to_string(model.count)),
    glui.button("增加") |> glui.on_click(Increment),
  ])
}
```

Each node position inside a template is a **Site**. One site can reference multiple **Slots** (for example, a dynamic label, a click message, dynamic attributes, and dynamic styles).

| UI expression | Lowered representation | When `count` changes from `0` to `1` |
| --- | --- | --- |
| `"计数器"` | Static text on `Element` site | Not evaluated |
| `int.to_string(model.count)` | `Binding` slot reading `fields [0]` (`count`) | Evaluates to `"1"` and updates the text node |
| `"增加"` | Static button label on `Element` site | Not evaluated |
| `Increment` | `constant` `Click` binding slot | Reused without re-evaluation |

When the button is clicked, the runtime dispatches `Increment` to `update`. **Changes in the model—not the message constructor—determine what updates.** If `count` is already `0` and the user clicks Reset, `update` still runs, but the runtime verifies that field `0` did not change and skips the text binding.

## Inspecting Compiler Output with `glui dump`

From the repository root, inspect any example's lowered `GLUI v6` package:

```sh
./glui dump --entry counter
./glui dump --entry todos
./glui dump --entry grid
```

For `counter`, the template and slot section looks like this:

```text
GLUI v6: Glui · Counter (420×300), 7 sites, 6 styles, 4 bindings
sub 0: params=0
site 0: parent=None Element { kind: Column, style: 0, text: "", placeholder: "", binding: None, click: None, input: None }
site 1: parent=Some(0) Element { kind: Text, style: 1, text: "计数器", placeholder: "", binding: None, click: None, input: None }
site 2: parent=Some(0) Element { kind: Text, style: 2, text: "", placeholder: "", binding: Some(0), click: None, input: None }
site 3: parent=Some(0) Element { kind: Row, style: 3, text: "", placeholder: "", binding: None, click: None, input: None }
site 4: parent=Some(3) Element { kind: Button, style: 4, text: "减少", placeholder: "", binding: None, click: Some(1), input: None }
site 5: parent=Some(3) Element { kind: Button, style: 4, text: "归零", placeholder: "", binding: None, click: Some(2), input: None }
site 6: parent=Some(3) Element { kind: Button, style: 5, text: "增加", placeholder: "", binding: None, click: Some(3), input: None }
slot 0: fn 2 (fields [0]) owner=0
slot 1: fn 3 (constant) owner=0
slot 2: fn 4 (constant) owner=0
slot 3: fn 5 (constant) owner=0
```

### Reading `dump` Output

Start with `sub` and `site` lines to find slot indices (`binding`, `click`, `input`, `selector`, `list`, `Fragment`, or `modifiers`), then look up each slot in the `slot` list. Bytecode function IDs (`fn N`) and site/slot numbers are build-specific; do not rely on them staying stable across edits.

| Element / tag | Meaning |
| --- | --- |
| `sub N: params=K` | A `SubTemplate` (`sub 0` is the root; higher indices are `Branch` arms or `Keyed` row templates taking `K` lexical parameters) |
| `Element { ... }` | Static primitive node (`Column`, `Row`, `Button`, `Text`, `Input`) with optional `binding`, `click`, `input` slot indices |
| `Branch { selector, shape, arms }` | Conditional `case` returning a `Node` or `Children`; `selector` returns a variant selecting an arm subtemplate and its pattern-bound `params` |
| `Keyed { list, row }` | Dynamic list from `glui.keyed_list` / `keyed_list_by`; `list` returns `#(items, keys)` and `row` is a 1-param row `SubTemplate` |
| `Fragment(S)` / `Fragment(children, S)` | Dynamic subtree evaluated by the VM via slot `S` when static splitting does not apply |
| `modifiers: [...]` | Ordered innermost-to-outermost `Attr` (`Static`/`Fixed`/`Dynamic`), `Handler` (`Fixed`/`Dynamic`), and `Style` (`Static`/`Dynamic`) modifiers |
| `derived` | `SlotKind::Derived`: a shared lexical computation (e.g., a `let` binding or lifted helper argument) cached with equality cutoff |
| `(constant)` | `reads == Some([])` and `inputs` is empty: evaluated only on initial mount/activation |
| `(fields [0, ...])` | `reads == Some(fields)`: re-evaluated when any listed top-level model field cannot be proven equal (`fields []` appears when a slot reads no model fields directly and depends only on `inputs`) |
| `(whole model)` | `reads == None`: skipped only when the entire model is proven equal within budget |
| `inputs=[Derived(D), Param { owner, index }]` | Lexical values passed after `model` to this slot function |
| `owner=N` | Owning `SubTemplate` index; slots execute only while their owning subtemplate is active |

Source: [`crates/runtime/src/lib.rs`](../crates/runtime/src/lib.rs) (`dump`) and [`crates/bytecode/src/view.rs`](../crates/bytecode/src/view.rs).

## How the Compiler Determines Granularity

Reactivity has two orthogonal axes:

1. **Structural granularity**: How much UI a site owns (`Element`, `Branch`, `Keyed`, vs. `Fragment`).
2. **Dependency precision**: Which model changes trigger a slot (`constant`, `fields [...]`, `inputs=[...]`, vs. `whole model`).

A `Fragment` can still depend on a single field (`fields [12, 13]`), and a single text binding can depend on `whole model`.

### 1. Templates, Component Inlining, `Derived`, `Branch`, and `Keyed`

[`compiler/view.rs`](../compiler/view.rs) analyzes the type-checked `view` expression:

- **Primitive nodes & modifiers**: Recognizes `glui.column`, `row`, `text`, `button`, `input`, static/dynamic attributes (`id`, `role`, `label`, `disabled`, `selected`, `attr`, etc.), event handlers (`on_click`, `listen`), and style lists. Mixed style lists (`[static1, dynamic, static2]`) are split into `Static` and `Dynamic` style modifiers while preserving cascade order.
- **Component/helper expansion**: Non-recursive user functions returning `glui.Node` (such as `c.button`, `c.input`, and custom view helpers) are inlined into templates up to expansion bounds (wrapper depth 8, 64 subtemplate scopes, expansion fuel 8192). Strict scalar arguments that are reused or may trap are lifted into `Derived` slots when deterministic to preserve Gleam's left-to-right evaluation semantics.
- **Local `let` bindings (`Derived` slots)**: Multi-statement `view` functions and blocks starting with irrefutable `let` bindings no longer force the root into a `Fragment`. Single-use `Node` locals alias structurally, constant locals fold, and shared or non-total deterministic locals become `SlotKind::Derived` slots that feed downstream slots via `SlotInput::Derived`.
- **Conditionals (`Branch`)**: `case` expressions producing a `Node` or `List(Node)` compile into `Content::Branch`. Each arm becomes its own `SubTemplate`, and live pattern-bound variables become `Param` inputs—so inactive arms never evaluate.
- **Keyed lists (`Keyed`)**: `glui.keyed_list` and `glui.keyed_list_by` compile into `Content::Keyed` with a dedicated row `SubTemplate` (`params=1`) whose item is passed as `Param`. If a named row renderer cannot be split structurally, only the row body falls back to a row-level `Fragment` while preserving keyed reconciliation.

### 2. When Expressions Fall Back to `Fragment`

Falling back to `Fragment` preserves exact Gleam semantics—it is not a compilation error and does not automatically destroy retained subtrees on every update. Fallbacks occur when:

- A block uses `let assert`, `use`, a refutable pattern, a non-deterministic shared `let` (e.g., indirect call or random), or a strict evaluation order that cannot be preserved safely.
- A helper call exceeds expansion bounds, is recursive, or invokes an indirect/higher-order renderer function.
- Children are constructed dynamically (e.g., `list.map` / `list.filter` instead of literal lists, `case`, or `keyed_list`), or sibling elements mix dynamic `id` attributes in ways that could collide across sites.
- `glui.input` uses a dynamic placeholder, or a `case` exceeds branch/input limits (`MAX_SLOT_INPUTS = 256`).
- `GLUI_FORCE_FRAGMENT=1` is set (used by differential tests to verify template vs. fragment semantic parity).

### 3. Static Read Sets & Cross-Function Summaries

[`compiler/lower/emit.rs`](../compiler/lower/emit.rs) and [`compiler/lower/summaries.rs`](../compiler/lower/summaries.rs) track model field reads statically:

- **Direct field projections**: For single-constructor records and tuples (`Projection::Total`), accessing `model.count` or destructuring `model` records only the accessed top-level field index (`fields [0]`). Nested accesses like `model.user.name` record the top-level field (`user`).
- **Cross-function read summaries**: Passing a projectable `model` directly to a known named function (for example, `viewport(model)` in `grid.gleam`) does **not** degrade to `whole model`. The compiler builds the call graph of reachable named functions, computes strongly connected components, and propagates exact parameter field reads backward through acyclic functions.
- **When a slot degrades to `whole model`**:
  - The model type has multiple constructors or undergoes a variant match.
  - `model` is captured inside a closure, returned, stored in a data structure, passed to an indirect call or builtin/native function, or passed through a recursive cycle.

Unlike runtime signals, static analysis is sound over all control-flow paths: all arms of a `case` inside a slot contribute to its static read set even if only one arm executes on a given update. Glui may over-approximate dependencies, never drop a real one.

### Comparing Real Examples (`counter`, `todos`, `grid`)

| Example | Real `GLUI v6` `dump` summary | What it illustrates |
| --- | --- | --- |
| [`counter`](../examples/src/counter.gleam) | `7 sites, 6 styles, 4 bindings` | Static structure; only `slot 0` reads `fields [0]` (`count`), and all three buttons have `constant` click slots. |
| [`todos`](../examples/src/todos.gleam) | `38 sites, 27 styles, 46 bindings, 5 derived` across 14 subtemplates (`sub 0`..`sub 13`), **0 `whole model` slots** | `c.input` / `c.button` inline cleanly into `Element` sites; `slot 21` (`derived`, `fields [0, 3, 4]`) computes `tasks.visible(...)` once and feeds both the empty-state `Branch` selector (`slot 22`) and `Keyed` list (`slot 26`); `sub 5` is the row template taking `Param { owner: 5, index: 0 }`. |
| [`grid`](../examples/src/grid.gleam) | `30 sites, 18 styles, 31 bindings, 4 derived` across 6 subtemplates (`sub 0`..`sub 5`) | `let windowed = viewport(model)` compiles to `slot 0: derived (fields [0, 1, 2, 3])` via cross-function read summaries; `model.mode` compiles to a 5-arm `Branch`; only the 4 virtualized data-widget arms (`sub 1`..`sub 4`) use `whole model` fragments, while the tree arm (`sub 5`) reads `fields [12, 13]` and the chrome/toolbar/footer update via fine-grained bindings and `Derived(0)`. |

## Runtime Planning, Cutoffs, and Publishing

[`crates/vm/src/verify.rs`](../crates/vm/src/verify.rs) verifies template/slot dominance on load and builds a lexical `ExecutionPlan` per `SubTemplate`. At runtime, [`crates/runtime-core/src/app.rs`](../crates/runtime-core/src/app.rs) (`Dependencies`, `plan`, `publish`) and [`crates/runtime-core/src/app/branch.rs`](../crates/runtime-core/src/app/branch.rs) execute updates transactionally:

1. **Reverse index (`Dependencies`)**: On load, Glui indexes top-level model fields to subscribed non-row slots, tracks `whole model` and `volatile` (random-using) slots, records `Derived` and `Param` consumer fan-out edges, and aggregates each `Keyed` row template's external model/input captures.
2. **Bounded change detection (`schedule`)**: After `update` returns, Glui compares relevant fields (or the whole model if needed) with `vm.same_bounded(..., REUSE_WORK)` (`REUSE_WORK = 64 * 1024`). Representation equality distinguishes `-0.0` from `0.0` and compares closure captures. Only `Some(true)` skips work; budget exhaustion conservatively treats the value as changed.
3. **Lexical evaluation & cutoffs (`evaluate_block`)**: Active subtemplates run in lexical order; inactive branch arms are skipped.
   - A `Derived` slot compares its new result against the cached value with `same_bounded`. On `Some(true)`, it **cuts off** propagation and does not enqueue downstream consumers.
   - A `Branch` selector that stays on the same arm compares each `Param` individually and only dirties consumers of changed params; switching arms activates the incoming arm cold and deactivates the outgoing arm.
   - `schedule_captures` re-triggers active `Keyed` rows whose captured model fields or enclosing inputs changed even if the list slot itself did not re-run.
4. **Atomic transaction & budgets (`plan`)**: Evaluated slots are normalized in preorder (dropping descendants superseded by an enclosing `Fragment`, `Branch`, or `Keyed` replacement), validated, and checked against retained memory limits (32 MiB / 4M visits across active derived values, scope params, and keyed lists). If `update`, any slot, budget check, or effect/subscription preparation fails, the entire transaction rolls back and leaves the previous `Model` and scene intact.
5. **Scene commit (`publish`)**: Commits the new model, derived cache, and active scopes, then applies pending patches **right-to-left** so structural splices never invalidate earlier offsets. Text bindings notify the painter only when the string actually differs; click/input handlers swap in place; structural or `id` changes re-index the scene.

## Diagnosing Reactivity

`glui dump` shows static structure and dependencies, not which slots fired on a specific click. Combine it with runtime tools (see [Testing, Debugging & Performance](testing-and-debugging.md)):

- **Visual overlay**: In `dev` (or with `GLUI_INSPECT=1`), press `F12` for the inspector and `F7` to highlight dirty target nodes and CPU damage rects. **Dirty bindings ≠ repainted pixels**: a binding can produce the same text or only replace a click handler.
- **Per-turn slot trace**: Run with `GLUI_SLOT_TRACE=-` (stderr) or an absolute file path to emit per-turn JSON records of executed slots.
- **Compiler reactivity report**: Set `GLUI_REACTIVITY_REPORT=-` (or a file path) during compilation to inspect exact fallback reasons (`scoped_view`, `non_primitive_call`, `dynamic_children`, etc.) in JSON.
- **Parity check**: Run with `GLUI_FORCE_FRAGMENT=1` to compare template-optimized behavior against pure fragment evaluation.
