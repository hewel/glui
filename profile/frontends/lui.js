import { start } from "../../adapters/lui/build/dev/javascript/ibex_blitz_lui/ibex_blitz.mjs"
import { List$Empty$const as empty, prepend, toList } from "../../adapters/lui/build/dev/javascript/lui/gleam.mjs"
import { Some } from "../../adapters/lui/build/dev/javascript/gleam_stdlib/gleam/option.mjs"
import * as component from "../../adapters/lui/build/dev/javascript/lui/lui/component.mjs"
import * as html from "../../adapters/lui/build/dev/javascript/lui/lui/html.mjs"
import { emit, stay } from "../../adapters/lui/build/dev/javascript/lui/lui/step.mjs"
import {
  byAmount, header, initial, insights, kpis, messages, order, orderRow, passing, range, rowHeight, sidebar, spec, topbar, update
} from "./view.js"

function h(tag, props, children) {
  const kids = children === undefined ? empty : Array.isArray(children) ? toList(children)
    : prepend(typeof children === "string" ? html.text(children) : children, empty)
  let node = html.el(tag, kids)
  for (const name in props) {
    const value = props[name]
    switch (name) {
      case "key": node = html.key(node, value); break
      case "class": node = html.class$(node, value); break
      case "click": node = html.on_click(node, value()); break
      case "input": node = html.on_input(node, value); break
      default: node = html.attr(node, name, value)
    }
  }
  return node
}

// Section messages flow through Lui's child runtime. Only the parent owns state.
const message = (type, value) => ({ type, value })
const sort = () => message("sort")
const forward = (msg) => new Some(msg)
const noModel = () => stay(undefined)
function section(name, view) {
  const child = component.new$(name, noModel, (model, msg) => emit(stay(model), msg),
    (_ctx, _model, props) => view(h, props, message))
  return (props) => component.child(child, name, props, forward)
}

const Sidebar = section("Sidebar", sidebar)
const Topbar = section("Topbar", topbar)
const Insights = section("Insights", insights)
const row = (item) => orderRow(h, item)
const Orders = section("Orders", (_, props) => {
  const rows = passing(props)
  let kids = empty
  for (let i = rows.length - 1; i >= 0; i--) {
    const item = rows[i]
    kids = prepend(html.lazy(String(item.number), item, row), kids)
  }
  const head = html.key(header(h, props.sorted, sort), "header")
  return html.class$(html.div(prepend(head, kids)), "card orders")
})

function page({ active, series, compare, shown, sorted, query }) {
  switch (spec.navItems[active].page) {
    case "overview": return html.key(h("div", { class: "content__body" }, [
      html.lazy("kpis", h, kpis), Insights({ series, compare, shown }), Orders({ query, shown, sorted })
    ]), "overview")
    case "messages": return html.lazy("messages", h, messages)
    case "empty": return html.key(h("div", { class: "content__body empty" },
      h("span", { class: "empty__label" }, spec.texts.emptyLabel)), "empty")
  }
}

function dashboard(_ctx, model) {
  const { active, query, live, menu } = model
  return h("div", { class: "dash" }, [
    Sidebar(active), h("div", { class: "main" }, [
      Topbar({ active, query, live, menu }), h("main", { class: "content" }, page(model))
    ])
  ])
}

function listRow(index) {
  return h("div", { class: "list__row" }, row(order(spec.names, index)))
}

function spacer(key, count) {
  return html.key(h("div", { style: `height:${count * rowHeight}px` }), key)
}

function scroll(payload) {
  return new Some(message("scroll", range(payload.scroll_top, payload.client_height)))
}

function list(_ctx, { sorted, first, end }) {
  let rows = prepend(spacer("below", spec.count - end), empty)
  for (let i = end - 1; i >= first; i--) {
    const index = sorted === null ? i : sorted[i]
    rows = prepend(html.lazy(String(index), index, listRow), rows)
  }
  const sizer = html.class$(html.div(prepend(spacer("above", first), rows)), "list__sizer")
  return h("div", { class: "list" }, [
    header(h, sorted !== null, sort), html.on_scroll(h("div", { class: "list__rows" }, sizer), scroll)
  ])
}

function updateList(state, { type, value }) {
  if (type === "sort") return stay({ ...state, sorted: state.sorted === null ? byAmount(spec.count) : null })
  return stay(state.first === value.first && state.end === value.end ? state : { ...state, ...value })
}

const app = spec.scenario === "list"
  ? component.simple("OrderList", () => stay({ sorted: null, ...range() }), updateList, list)
  : component.simple("Dashboard", () => stay(initial()), (state, msg) => stay(update(state, msg.type, msg.value)), dashboard)
start(app, undefined)
