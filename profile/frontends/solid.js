import { createMemo, createSignal, mapArray, repeat } from "solid-js";
import { h, insert, start } from "../../adapters/solid.ts";
import { byAmount, initial, kpis, messages, order, orderRow, passing, range, rowHeight, spec } from "./view.js";

const { texts } = spec;

function Switch(on, label, click) {
  return h("button", {
    class: () => on() ? "switch on" : "switch",
    role: "switch",
    "aria-checked": () => String(on()),
    "aria-label": label,
    click,
  }, h("span", { class: "switch__knob" }));
}

function Sidebar(active, navigate) {
  return h("nav", { class: "sidebar" }, [
    h("div", { class: "brand" }, [
      h("div", { class: "brand__logo" }),
      h("span", { class: "brand__name" }, texts.appName),
    ]),
    h("div", { class: "nav" }, spec.navItems.map((item, index) => h("button", {
      class: () => active() === index ? "nav__item active" : "nav__item",
      click: () => navigate(index),
    }, [
      h("span", { class: "nav__icon" }),
      h("span", { class: "nav__label" }, item.label),
      item.badge !== null && h("span", { class: "badge" }, String(item.badge)),
    ]))),
    h("div", { class: "user" }, [
      h("div", { class: "user__avatar" }, texts.userInitials),
      h("div", null, [
        h("div", { class: "user__name" }, texts.userName),
        h("div", { class: "user__role" }, texts.userRole),
      ]),
    ]),
  ]);
}

function Topbar(active, query, search, live, toggleLive, menu, setMenu) {
  const exportButton = h("button", {
    class: "button button--primary export__button",
    "aria-haspopup": "menu",
    "aria-expanded": () => String(menu()),
    click: () => setMenu((open) => !open),
  }, texts.exportLabel);
  const exports = h("div", { class: "export" }, exportButton);
  const closeMenu = () => setMenu(false);
  insert(exports, () => menu() ? h("div", { class: "menu", role: "menu" }, spec.menuItems.map((label) =>
    h("button", { class: "menu__item", role: "menuitem", click: closeMenu }, label))) : [], null);

  return h("header", { class: "topbar" }, [
    h("span", { class: "topbar__title" }, () => spec.navItems[active()].label),
    h("input", { class: "search", type: "text", placeholder: texts.searchPlaceholder, "attr:value": query, input: search }),
    h("div", { class: "live" }, Switch(live, texts.liveLabel, toggleLive)),
    h("div", { class: "live__spinner" }, () => live() ? h("div", { class: "spinner" }) : undefined),
    exports,
    h("div", { class: "topbar__avatar" }, texts.userInitials),
  ]);
}

function Chart(series, selectSeries, compare) {
  const selected = createMemo(() => spec.series[series()]);
  const count = createMemo(() => selected().bars.length);
  const bars = repeat(count, (index) => {
    const current = h("div", { class: "bar", style: () => `height:${selected().bars[index]}px` });
    const slot = h("div", { class: () => compare() ? "slot slot--compare" : "slot" }, current);
    insert(slot, () => compare() ? h("div", {
      class: "bar bar--previous",
      style: () => `height:${selected().previous[index]}px`,
    }) : [], current);
    return slot;
  });
  return h("div", { class: "card chart" }, [
    h("div", { class: "chart__head" }, [
      h("span", { class: "card__title" }, texts.chartTitle),
      h("div", { class: "segments", role: "tablist" }, spec.segments.map((label, index) => h("button", {
        class: () => series() === index ? "segment selected" : "segment",
        role: "tab",
        "aria-selected": () => String(series() === index),
        click: () => selectSeries(index),
      }, label))),
    ]),
    h("div", { class: "plot" }, [
      ...spec.gridLines.map((top) => h("div", { class: "grid", style: `top:${top}px` })),
      h("div", { class: "bars" }, bars),
    ]),
  ]);
}

function Filters(shown, toggleStatus, compare, toggleCompare, reset) {
  return h("div", { class: "card filters" }, [
    h("span", { class: "card__title" }, texts.filtersTitle),
    h("div", { class: "checks" }, spec.statuses.map((status, index) => h("label", { class: "check" }, [
      h("input", {
        class: "check__box",
        type: "checkbox",
        "attr:checked": () => shown()[index],
        click: () => toggleStatus(index),
      }),
      h("span", null, status.label),
    ]))),
    h("div", { class: "compare" }, [
      h("span", null, texts.compareLabel),
      Switch(compare, texts.compareLabel, toggleCompare),
    ]),
    h("div", { class: "actions" }, [
      h("button", { class: "button button--secondary", click: reset }, texts.resetLabel),
      h("button", { class: "button button--primary" }, texts.applyLabel),
    ]),
  ]);
}

const columnClasses = ["col-order", "col-customer", "col-status", "col-progress", "col-amount"];

function OrdersHeader(sorted, sort) {
  return h("div", { class: "orders__head" }, spec.columns.map((label, index) => index === spec.sortColumn
    ? h("button", { class: () => sorted() ? "sort sorted" : "sort", click: sort }, label)
    : h("span", { class: columnClasses[index] }, label)));
}

function Dashboard() {
  const defaults = initial();
  const [active, navigate] = createSignal(defaults.active);
  const [query, search] = createSignal(defaults.query);
  const [live, setLive] = createSignal(defaults.live);
  const [menu, setMenu] = createSignal(defaults.menu);
  const [series, selectSeries] = createSignal(defaults.series);
  const [compare, setCompare] = createSignal(defaults.compare);
  const [shown, setShown] = createSignal(defaults.shown);
  const [sorted, setSorted] = createSignal(defaults.sorted);
  const toggleLive = () => setLive((on) => !on);
  const toggleCompare = () => setCompare((on) => !on);
  const toggleStatus = (index) => setShown((statuses) => statuses.map((on, i) => i === index ? !on : on));
  const sort = () => setSorted((on) => !on);
  const reset = () => {
    search(defaults.query);
    setShown(defaults.shown);
    setCompare(defaults.compare);
    selectSeries(defaults.series);
    setSorted(defaults.sorted);
  };

  const page = createMemo(() => spec.navItems[active()].page);
  const content = h("main", { class: "content" }, () => {
    switch (page()) {
      case "overview": {
        // passing() keeps the immutable item objects; mapArray keys by identity.
        const rows = mapArray(() => passing({ query: query(), shown: shown(), sorted: sorted() }),
          (item) => orderRow(h, item));
        const orders = h("div", { class: "card orders" }, OrdersHeader(sorted, sort));
        insert(orders, rows, null);
        return h("div", { class: "content__body" }, [
          kpis(h),
          h("div", { class: "row2" }, [
            Chart(series, selectSeries, compare),
            Filters(shown, toggleStatus, compare, toggleCompare, reset),
          ]),
          orders,
        ]);
      }
      case "messages":
        return messages(h);
      case "empty":
        return h("div", { class: "content__body empty" }, h("span", { class: "empty__label" }, texts.emptyLabel));
    }
  });

  return h("div", { class: "dash" }, [
    Sidebar(active, navigate),
    h("div", { class: "main" }, [
      Topbar(active, query, search, live, toggleLive, menu, setMenu),
      content,
    ]),
  ]);
}

function List() {
  const [sorted, setSorted] = createSignal(null);
  const [viewport, setViewport] = createSignal(range(), {
    equals: (a, b) => a.first === b.first && a.end === b.end,
  });
  const scroll = ({ top, clientHeight }) => setViewport(range(top, clientHeight));
  const sort = () => setSorted((indices) => indices === null ? byAmount(spec.count) : null);
  const rows = mapArray(() => {
    const { first, end } = viewport();
    const indices = sorted();
    const visible = new Array(end - first);
    for (let i = first; i < end; i++) visible[i - first] = indices === null ? i : indices[i];
    return visible;
  }, (index) => h("div", { class: "list__row" }, orderRow(h, order(spec.names, index))));

  const above = h("div", { style: () => `height:${viewport().first * rowHeight}px` });
  const below = h("div", { style: () => `height:${(spec.count - viewport().end) * rowHeight}px` });
  const sizer = h("div", { class: "list__sizer" }, [above, below]);
  insert(sizer, rows, below);
  return h("div", { class: "list" }, [
    OrdersHeader(() => sorted() !== null, sort),
    h("div", { class: "list__rows", scroll }, sizer),
  ]);
}

start(spec.scenario === "app" ? Dashboard : List);
