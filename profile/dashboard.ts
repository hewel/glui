import * as Renderer from "../../../ui/packages/ui/src/Renderer.ts"
import { Dashboard } from "../../../gui-bench/apps/effect-shared/dashboard.ts"
import { elements, type Spec } from "../../../gui-bench/apps/effect-shared/data.ts"
import { OrderList } from "../../../gui-bench/apps/effect-shared/orders.ts"
import { start } from "../adapters/effect.ts"

// The payload varies per VM; the same module handles every scenario and row count.
declare const blitzPayload: string
const benchSpec: typeof Spec.Type = JSON.parse(blitzPayload)
const props = { spec: benchSpec }
if (benchSpec.scenario === "app") {
  start((root) => Renderer.mount(Dashboard, props, root), elements)
} else {
  // The shared benchmark's range model only consumes the vertical viewport.
  start((root) => Renderer.mount(OrderList, props, root), elements,
    ({ top, clientHeight }) => ({ top, height: clientHeight }))
}
