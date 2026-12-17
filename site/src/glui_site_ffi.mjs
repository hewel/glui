export function read_initial_locale() {
  if (typeof document === "undefined") return "en";
  const attr = document.documentElement.getAttribute("data-locale");
  if (attr === "zh") return "zh";
  const path = typeof window !== "undefined" ? window.location.pathname : "";
  if (path === "/zh" || path.startsWith("/zh/")) return "zh";
  return "en";
}

export function set_document_locale(code) {
  if (typeof document === "undefined") return;
  document.documentElement.lang = code === "zh" ? "zh-CN" : "en";
  document.documentElement.setAttribute("data-locale", code);
  if (typeof window !== "undefined" && window.history && window.history.replaceState) {
    try {
      const url = new URL(window.location.href);
      const target = code === "zh" ? "/zh/" : "/";
      if (url.pathname === "/" || url.pathname === "/index.html" || url.pathname === "/zh" || url.pathname === "/zh/" || url.pathname === "/zh/index.html") {
        // Only rewrite path when running on http/https so file:// still works
        if (url.protocol === "http:" || url.protocol === "https:") {
          window.history.replaceState(null, "", target + url.hash);
        }
      }
    } catch (_) {
      // ignore history errors in sandboxed iframes
    }
  }
}

export function copy_text(text) {
  if (typeof navigator !== "undefined" && navigator.clipboard && navigator.clipboard.writeText) {
    navigator.clipboard.writeText(text).catch(() => fallback_copy(text));
    return;
  }
  fallback_copy(text);
}

function fallback_copy(text) {
  if (typeof document === "undefined") return;
  const el = document.createElement("textarea");
  el.value = text;
  el.setAttribute("readonly", "");
  el.style.position = "fixed";
  el.style.opacity = "0";
  document.body.appendChild(el);
  el.select();
  try {
    document.execCommand("copy");
  } catch (_) {
    // ignore
  }
  document.body.removeChild(el);
}

export function schedule_timeout(ms, callback) {
  if (typeof window !== "undefined" && typeof window.setTimeout === "function") {
    window.setTimeout(callback, ms);
  }
}

// Progressive scroll-reveal choreography (never hides content without JS or under reduced-motion)
if (
  typeof window !== "undefined" &&
  typeof document !== "undefined" &&
  "IntersectionObserver" in window &&
  !window.matchMedia("(prefers-reduced-motion: reduce)").matches
) {
  const initReveal = () => {
    const nodes = Array.from(document.querySelectorAll("[data-reveal]"));
    if (!nodes.length) return;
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
      { rootMargin: "0px 0px -4% 0px", threshold: 0.02 }
    );
    for (const el of nodes) {
      const rect = el.getBoundingClientRect();
      if (rect.top < vh * 0.96) {
        el.setAttribute("data-shown", "1");
      } else {
        io.observe(el);
      }
    }
  };
  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", initReveal, { once: true });
  } else {
    requestAnimationFrame(initReveal);
  }
}
