let activeHeadingCb = null;
let lastReportedHeading = "";
let spyRaf = 0;
let listenersInstalled = false;

export function read_initial_url() {
  if (typeof window === "undefined") return ["/", ""];
  return [window.location.pathname || "/", window.location.hash || ""];
}

export function push_url(path, hash) {
  if (typeof window === "undefined") return;
  try {
    const cleanHash = normalizeHash(hash);
    const target = path + cleanHash;
    const current = window.location.pathname + window.location.hash;
    if (
      (window.location.protocol === "http:" || window.location.protocol === "https:") &&
      window.history &&
      window.history.pushState &&
      current !== target
    ) {
      window.history.pushState(null, "", target);
    }
  } catch (_) {
    // ignore in restricted contexts
  }
}

export function replace_url(path, hash) {
  if (typeof window === "undefined") return;
  try {
    const cleanHash = normalizeHash(hash);
    const target = path + cleanHash;
    if (
      (window.location.protocol === "http:" || window.location.protocol === "https:") &&
      window.history &&
      window.history.replaceState
    ) {
      window.history.replaceState(null, "", target);
    }
  } catch (_) {
    // ignore
  }
}

export function sync_head(lang, locale, title, description) {
  if (typeof document === "undefined") return;
  document.documentElement.lang = lang;
  document.documentElement.setAttribute("data-locale", locale);
  document.title = title;
  setMeta("meta[name='description']", description);
  setMeta("meta[property='og:title']", title);
  setMeta("meta[property='og:description']", description);
}

function setMeta(selector, content) {
  const el = document.querySelector(selector);
  if (el) el.setAttribute("content", content);
}

export function install_spa_listeners(
  onNavigate,
  onOpenSearch,
  onCloseSearch,
  onActiveHeading
) {
  activeHeadingCb = onActiveHeading;
  if (listenersInstalled || typeof window === "undefined" || typeof document === "undefined") {
    return;
  }
  listenersInstalled = true;

  // Browser back / forward
  window.addEventListener("popstate", () => {
    onNavigate(window.location.pathname || "/", window.location.hash || "", false);
  });

  // Delegated SPA navigation for all internal <a href="..."> links
  document.addEventListener("click", (e) => {
    if (
      e.defaultPrevented ||
      e.button !== 0 ||
      e.metaKey ||
      e.ctrlKey ||
      e.shiftKey ||
      e.altKey
    ) {
      return;
    }
    const anchor = e.target && e.target.closest ? e.target.closest("a[href]") : null;
    if (!anchor) return;
    if (anchor.hasAttribute("download") || anchor.hasAttribute("data-no-spa")) return;
    const target = anchor.getAttribute("target");
    if (target && target !== "_self") return;

    const rawHref = anchor.getAttribute("href") || "";
    if (
      rawHref === "" ||
      rawHref.startsWith("mailto:") ||
      rawHref.startsWith("tel:") ||
      rawHref.startsWith("javascript:")
    ) {
      return;
    }

    let url;
    try {
      url = new URL(anchor.href, window.location.href);
    } catch (_) {
      return;
    }
    if (url.origin !== window.location.origin) return;

    e.preventDefault();
    onNavigate(url.pathname || "/", url.hash || "", true);
  });

  // Global keyboard shortcuts: Cmd/Ctrl+K or '/' to open search, Escape to close
  document.addEventListener("keydown", (e) => {
    if ((e.metaKey || e.ctrlKey) && (e.key === "k" || e.key === "K")) {
      e.preventDefault();
      onOpenSearch();
      return;
    }
    if (e.key === "Escape") {
      onCloseSearch();
      return;
    }
    if (
      e.key === "/" &&
      !e.metaKey &&
      !e.ctrlKey &&
      !e.altKey &&
      !isEditableElement(document.activeElement)
    ) {
      e.preventDefault();
      onOpenSearch();
    }
  });

  // Throttled scroll-spy for active docs TOC heading
  window.addEventListener(
    "scroll",
    () => {
      if (spyRaf) return;
      spyRaf = window.requestAnimationFrame(() => {
        spyRaf = 0;
        computeActiveHeading();
      });
    },
    { passive: true }
  );
}

function isEditableElement(el) {
  if (!el) return false;
  const tag = (el.tagName || "").toUpperCase();
  return tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT" || el.isContentEditable;
}

export function refresh_docs_spy() {
  if (typeof window === "undefined") return;
  lastReportedHeading = "";
  window.requestAnimationFrame(() => {
    window.requestAnimationFrame(() => {
      computeActiveHeading();
    });
  });
}

function computeActiveHeading() {
  if (!activeHeadingCb || typeof document === "undefined") return;
  const headings = Array.from(
    document.querySelectorAll(".docs-prose .docs-h2[id], .docs-prose .docs-h3[id]")
  );
  if (!headings.length) {
    if (lastReportedHeading !== "") {
      lastReportedHeading = "";
      activeHeadingCb("");
    }
    return;
  }

  // If scrolled to the very bottom of the document, highlight the last heading
  const scrollBottom = window.scrollY + window.innerHeight;
  const docHeight = document.documentElement.scrollHeight;
  let active = headings[0].id;
  if (docHeight - scrollBottom < 36) {
    active = headings[headings.length - 1].id;
  } else {
    const threshold = 112; // sticky topbar (64px) + breathing room
    for (const h of headings) {
      const top = h.getBoundingClientRect().top;
      if (top <= threshold) {
        active = h.id;
      } else {
        break;
      }
    }
  }

  if (active !== lastReportedHeading) {
    lastReportedHeading = active;
    activeHeadingCb(active);
  }
}

export function scroll_after_navigation(hash) {
  if (typeof window === "undefined" || typeof document === "undefined") return;
  const id = normalizeHash(hash).replace(/^#/, "");
  window.requestAnimationFrame(() => {
    window.requestAnimationFrame(() => {
      if (id) {
        const el = document.getElementById(id);
        if (el) {
          const reduced = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
          el.scrollIntoView({ behavior: reduced ? "auto" : "smooth", block: "start" });
          if (activeHeadingCb) {
            lastReportedHeading = id;
            activeHeadingCb(id);
          }
          return;
        }
      }
      window.scrollTo({ top: 0, behavior: "auto" });
    });
  });
}

export function refresh_reveals() {
  if (typeof window === "undefined" || typeof document === "undefined") return;
  const reduced = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
  const run = () => {
    const nodes = Array.from(document.querySelectorAll("[data-reveal]"));
    if (!nodes.length) return;
    if (reduced || !("IntersectionObserver" in window)) {
      for (const el of nodes) el.setAttribute("data-shown", "1");
      return;
    }
    document.documentElement.classList.add("reveal-ready");
    const vh = window.innerHeight || 900;
    const io = new IntersectionObserver(
      (entries) => {
        for (const entry of entries) {
          if (entry.isIntersecting) {
            entry.target.setAttribute("data-shown", "1");
            io.unobserve(entry.target);
          }
        }
      },
      { rootMargin: "0px 0px -2% 0px", threshold: 0.01 }
    );
    for (const el of nodes) {
      if (el.getAttribute("data-shown") === "1") continue;
      const rect = el.getBoundingClientRect();
      if (rect.top < vh * 0.98) {
        el.setAttribute("data-shown", "1");
      } else {
        io.observe(el);
      }
    }
  };
  window.requestAnimationFrame(() => window.requestAnimationFrame(run));
}

export function focus_element(id) {
  if (typeof document === "undefined") return;
  window.requestAnimationFrame(() => {
    const el = document.getElementById(id);
    if (el && typeof el.focus === "function") {
      el.focus();
      if (typeof el.select === "function") el.select();
    }
  });
}

export function copy_text(text, onDone) {
  if (typeof navigator !== "undefined" && navigator.clipboard && navigator.clipboard.writeText) {
    navigator.clipboard
      .writeText(text)
      .then(() => onDone(true))
      .catch(() => onDone(fallbackCopy(text)));
    return;
  }
  onDone(fallbackCopy(text));
}

export function copy_permalink(slug, onDone) {
  if (typeof window === "undefined") {
    onDone(false);
    return;
  }
  const cleanHash = "#" + slug;
  replace_url(window.location.pathname || "/", cleanHash);
  scroll_after_navigation(cleanHash);
  const fullUrl = window.location.origin + (window.location.pathname || "/") + cleanHash;
  copy_text(fullUrl, onDone);
}

function fallbackCopy(text) {
  if (typeof document === "undefined") return false;
  const el = document.createElement("textarea");
  el.value = text;
  el.setAttribute("readonly", "");
  el.style.position = "fixed";
  el.style.opacity = "0";
  document.body.appendChild(el);
  el.select();
  let ok = false;
  try {
    ok = document.execCommand("copy");
  } catch (_) {
    ok = false;
  }
  document.body.removeChild(el);
  return ok;
}

export function schedule_timeout(ms, callback) {
  if (typeof window !== "undefined" && typeof window.setTimeout === "function") {
    window.setTimeout(callback, ms);
  }
}

function normalizeHash(hash) {
  if (!hash) return "";
  return hash.startsWith("#") ? hash : "#" + hash;
}
