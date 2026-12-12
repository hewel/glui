import { cents, order } from "../../../../gui-bench/apps/tauri/ui/src/order.ts"

// The benchmark payload belongs to this application, not the native host.
export const spec = JSON.parse(globalThis.blitzPayload)

// Shared data work, not a renderer: h constructs each framework's own nodes.
export { order }
export const rowHeight = 52
const columns = ["col-order", "col-customer", "col-status", "col-progress", "col-amount"]

export function range(top = 0, height = 800 - 44) {
  const offset = Math.min(Math.max(top, 0), Math.max(0, spec.count * rowHeight - height))
  return {
    first: Math.max(0, Math.floor(offset / rowHeight) - 8),
    end: Math.min(spec.count, Math.ceil((offset + height) / rowHeight) + 8)
  }
}

// Same stable numeric sort as the tuned Effect edition: negative amount in
// the high word, original index in the low word. Keys fit in 53 bits.
export function byAmount(count) {
  const keys = new Float64Array(count)
  for (let i = 0; i < count; i++) keys[i] = i - cents(i) * 0x1_0000_0000
  return new Uint32Array(keys.sort())
}

function filters() {
  return { query: "", shown: spec.statuses.map(() => true), compare: false, series: 0, sorted: false }
}

export function initial() {
  return { active: 0, menu: false, live: false, ...filters() }
}

export function update(state, type, value) {
  switch (type) {
    case "nav": return { ...state, active: value }
    case "search": return { ...state, query: value }
    case "status": return { ...state, shown: state.shown.map((on, i) => i === value ? !on : on) }
    case "compare": return { ...state, compare: !state.compare }
    case "series": return { ...state, series: value }
    case "sort": return { ...state, sorted: !state.sorted }
    case "reset": return { ...state, ...filters() }
    case "menu": return { ...state, menu: !state.menu }
    case "closeMenu": return { ...state, menu: false }
    case "live": return { ...state, live: !state.live }
    default: throw Error(`Unexpected dashboard action ${type}`)
  }
}

export function passing({ query, shown, sorted }) {
  const search = query.toLowerCase()
  const rows = spec.orders.filter((item) => shown[item.status] && item.customer.toLowerCase().includes(search))
  if (sorted) rows.sort((a, b) => b.cents - a.cents)
  return rows
}

export function header(h, sorted, sort) {
  return h("div", { class: "orders__head" }, spec.columns.map((label, i) => i === spec.sortColumn
    ? h("button", { class: sorted ? "sort sorted" : "sort", click: sort }, label)
    : h("span", { class: columns[i] }, label)))
}

export function orderRow(h, item) {
  const status = spec.statuses[item.status]
  return h("div", { class: "order" }, [
    h("span", { class: "col-order order__number" }, item.numberText),
    h("div", { class: "col-customer" }, [
      h("span", { class: "avatar", style: `background-color:${item.avatar}` }, item.initials),
      h("span", null, item.customer)
    ]),
    h("div", { class: "col-status" }, h("span", {
      class: "pill status", style: `background-color:${status.background};color:${status.color}`
    }, status.label)),
    h("div", { class: "col-progress" }, h("div", { class: "progress" },
      h("div", { class: "progress__fill", style: `width:${item.progress}%` }))),
    h("span", { class: "col-amount order__amount" }, item.amount)
  ])
}

export function sidebar(h, active, send) {
  const { texts, navItems } = spec
  return h("nav", { class: "sidebar" }, [
    h("div", { class: "brand" }, [h("div", { class: "brand__logo" }), h("span", { class: "brand__name" }, texts.appName)]),
    h("div", { class: "nav" }, navItems.map((item, i) => {
      const children = [h("span", { class: "nav__icon" }), h("span", { class: "nav__label" }, item.label)]
      if (item.badge !== null) children.push(h("span", { class: "badge" }, String(item.badge)))
      return h("button", { class: i === active ? "nav__item active" : "nav__item", click: () => send("nav", i) }, children)
    })),
    h("div", { class: "user" }, [
      h("div", { class: "user__avatar" }, texts.userInitials),
      h("div", null, [h("div", { class: "user__name" }, texts.userName), h("div", { class: "user__role" }, texts.userRole)])
    ])
  ])
}

function toggle(h, on, label, click) {
  return h("button", {
    class: on ? "switch on" : "switch", role: "switch", "aria-checked": String(on), "aria-label": label, click
  }, h("span", { class: "switch__knob" }))
}

export function topbar(h, { active, query, live, menu }, send) {
  const { texts, navItems, menuItems } = spec
  const actions = [h("button", {
    class: "button button--primary export__button", "aria-haspopup": "menu", "aria-expanded": String(menu), click: () => send("menu")
  }, texts.exportLabel)]
  if (menu) actions.push(h("div", { class: "menu", role: "menu" }, menuItems.map((label) =>
    h("button", { class: "menu__item", role: "menuitem", click: () => send("closeMenu") }, label))))
  return h("header", { class: "topbar" }, [
    h("span", { class: "topbar__title" }, navItems[active].label),
    h("input", { class: "search", type: "text", placeholder: texts.searchPlaceholder, value: query, input: (s) => send("search", s) }),
    h("div", { class: "live" }, toggle(h, live, texts.liveLabel, () => send("live"))),
    h("div", { class: "live__spinner" }, live ? h("div", { class: "spinner" }) : undefined),
    h("div", { class: "export" }, actions),
    h("div", { class: "topbar__avatar" }, texts.userInitials)
  ])
}

export function kpis(h) {
  return h("div", { class: "kpis" }, spec.kpis.map((kpi) => h("div", { class: "card kpi" }, [
    h("div", { class: "kpi__label" }, kpi.label),
    h("div", { class: "kpi__value" }, kpi.values[0]),
    h("span", { class: kpi.up ? "pill kpi__delta up" : "pill kpi__delta down" }, kpi.delta),
    h("div", { class: "spark" }, kpi.spark.map((height) => h("div", { class: "spark__bar", style: `height:${height}px` })))
  ])))
}

export function insights(h, { series, compare, shown }, send) {
  const { texts, segments, gridLines, statuses } = spec
  const data = spec.series[series]
  const plot = gridLines.map((top) => h("div", { class: "grid", style: `top:${top}px` }))
  plot.push(h("div", { class: "bars" }, data.bars.map((height, i) => {
    const bars = [h("div", { key: "current", class: "bar", style: `height:${height}px` })]
    if (compare) bars.unshift(h("div", { key: "previous", class: "bar bar--previous", style: `height:${data.previous[i]}px` }))
    return h("div", { class: compare ? "slot slot--compare" : "slot" }, bars)
  })))
  return h("div", { class: "row2" }, [
    h("div", { class: "card chart" }, [
      h("div", { class: "chart__head" }, [
        h("span", { class: "card__title" }, texts.chartTitle),
        h("div", { class: "segments", role: "tablist" }, segments.map((label, i) => h("button", {
          class: i === series ? "segment selected" : "segment", role: "tab", "aria-selected": String(i === series), click: () => send("series", i)
        }, label)))
      ]),
      h("div", { class: "plot" }, plot)
    ]),
    h("div", { class: "card filters" }, [
      h("span", { class: "card__title" }, texts.filtersTitle),
      h("div", { class: "checks" }, statuses.map((status, i) => h("label", { class: "check" }, [
        h("input", { class: "check__box", type: "checkbox", ...(shown[i] && { checked: "" }), click: () => send("status", i) }),
        h("span", null, status.label)
      ]))),
      h("div", { class: "compare" }, [h("span", null, texts.compareLabel), toggle(h, compare, texts.compareLabel, () => send("compare"))]),
      h("div", { class: "actions" }, [
        h("button", { class: "button button--secondary", click: () => send("reset") }, texts.resetLabel),
        h("button", { class: "button button--primary" }, texts.applyLabel)
      ])
    ])
  ])
}

export function messages(h) {
  return h("div", { class: "content__body feed" }, spec.messages.map((item) => h("div", { class: "card message" }, [
    h("span", { class: "message__avatar", style: `background-color:${item.avatar}` }, item.initials),
    h("div", { class: "message__text" }, [
      h("div", { class: "message__head" }, [h("span", { class: "message__author" }, item.author), h("span", { class: "message__time" }, item.time)]),
      h("div", { class: "message__body" }, item.body)
    ])
  ])))
}
