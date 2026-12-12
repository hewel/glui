import * as Renderer from "../../../ui/packages/ui/src/Renderer.ts"
import { Dashboard } from "../../../gui-bench/apps/effect-shared/dashboard.ts"
import { elements, type Spec } from "../../../gui-bench/apps/effect-shared/data.ts"
import { OrderList } from "../../../gui-bench/apps/effect-shared/orders.ts"
import { start } from "../bridge.ts"

// The Rust fixture embeds the same immutable gui-bench payload before either VM starts.
declare const benchSpec: typeof Spec.Type
const props = { spec: benchSpec }
if (benchSpec.scenario === "app") {
  start((root) => Renderer.mount(Dashboard, props, root), elements)
} else {
  start((root) => Renderer.mount(OrderList, props, root), elements)
}
