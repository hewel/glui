import { createElement as h, memo, useCallback, useState } from "react"
import { start } from "../../adapters/react.js"
import {
  byAmount, header, initial, insights, kpis, messages, order, orderRow,
  passing, range, rowHeight, sidebar, spec, topbar, update,
} from "./view.js"

const Sidebar = memo(({ active, send }) => sidebar(h, active, send))
const Topbar = memo((props) => topbar(h, props, props.send))
const Insights = memo((props) => insights(h, props, props.send))
const Kpis = memo(() => kpis(h))
const Messages = memo(() => messages(h))
const Header = memo(({ sorted, sort }) => header(h, sorted, sort))
const OrderRow = memo(({ item }) => orderRow(h, item))
const ListRow = memo(({ index }) => h("div", { class: "list__row" }, orderRow(h, order(spec.names, index))))

const DashboardOrders = memo(({ query, shown, sorted, sort }) => h("div", { class: "card orders" }, [
  h(Header, { key: "header", sorted, sort }),
  passing({ query, shown, sorted }).map((item) => h(OrderRow, { key: item.number, item })),
]))

const Overview = memo(({ query, shown, sorted, series, compare, send, sort }) => h("div", { class: "content__body" }, [
  h(Kpis, { key: "kpis" }),
  h(Insights, { key: "insights", series, compare, shown, send }),
  h(DashboardOrders, { key: "orders", query, shown, sorted, sort }),
]))

const EmptyPage = memo(() => h("div", { class: "content__body empty" },
  h("span", { class: "empty__label" }, spec.texts.emptyLabel)))

function Dashboard() {
  const [{ active, query, live, menu, series, compare, shown, sorted }, setState] = useState(initial)
  const send = useCallback((type, value) => setState((state) => update(state, type, value)), [])
  const sort = useCallback(() => send("sort"), [send])

  let page
  switch (spec.navItems[active].page) {
    case "overview": page = h(Overview, { query, shown, sorted, series, compare, send, sort }); break
    case "messages": page = h(Messages); break
    case "empty": page = h(EmptyPage); break
  }
  return h("div", { class: "dash" }, [
    h(Sidebar, { key: "sidebar", active, send }),
    h("div", { key: "main", class: "main" }, [
      h(Topbar, { key: "topbar", active, query, live, menu, send }),
      h("main", { key: "content", class: "content" }, page),
    ]),
  ])
}

const ListRows = memo(({ first, end, sorted, scroll }) => {
  const rows = new Array(end - first + 2)
  rows[0] = h("div", { key: "above", style: `height:${first * rowHeight}px` })
  for (let row = first; row < end; row++) {
    const index = sorted === null ? row : sorted[row]
    rows[row - first + 1] = h(ListRow, { key: index, index })
  }
  rows[rows.length - 1] = h("div", { key: "below", style: `height:${(spec.count - end) * rowHeight}px` })
  return h("div", { class: "list__rows", scroll }, h("div", { class: "list__sizer" }, rows))
})

function OrderList() {
  const [{ first, end }, setRange] = useState(() => range())
  const [sorted, setSorted] = useState(null)
  const sort = useCallback(() => setSorted((current) => current === null ? byAmount(spec.count) : null), [])
  const scroll = useCallback(({ top, clientHeight }) => {
    const next = range(top, clientHeight)
    setRange((current) => current.first === next.first && current.end === next.end ? current : next)
  }, [])

  return h("div", { class: "list" }, [
    h(Header, { key: "header", sorted: sorted !== null, sort }),
    h(ListRows, { key: "rows", first, end, sorted, scroll }),
  ])
}

start(h(spec.scenario === "app" ? Dashboard : OrderList))
