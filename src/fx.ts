// Pointer effects shared by the whole UI:
// - a soft spotlight that follows the cursor across glass surfaces
// - buttons that lean ("magnet") toward the cursor and spring back

const SPOT = ".glass, .panel, .btn, .input, .seg, .chip, .picker-btn, .status-pill, .menu, .modal, .outfit, .render";
const MAGNET = ".btn, .play-fab, .icon-btn, .chip, .picker-btn";
const PULL = 0.22; // how far a button follows the cursor
const MAX = 7; // px

// Groups where a single liquid "lens" glides to whichever item is hovered.
const LENS_GROUP = ".rows, .toolbar, .seg, .chips";
const LENS_ITEM = ".row, .btn, .seg > *, .chip";

let spotEl: HTMLElement | null = null;
let lensGroup: HTMLElement | null = null;
let magEl: HTMLElement | null = null;

export function installPointerFx() {
  if (window.matchMedia("(prefers-reduced-motion: reduce)").matches) return;
  window.addEventListener(
    "pointermove",
    (e) => {
      const t = e.target as Element | null;
      if (!t || !t.closest) return;

      const cls = document.documentElement.classList;
      const s = cls.contains("no-spot") ? null : t.closest<HTMLElement>(SPOT);
      if (spotEl && spotEl !== s) {
        spotEl.style.removeProperty("--mx");
        spotEl.style.removeProperty("--my");
      }
      spotEl = s;
      if (s) {
        const r = s.getBoundingClientRect();
        s.style.setProperty("--mx", `${e.clientX - r.left}px`);
        s.style.setProperty("--my", `${e.clientY - r.top}px`);
      }

      // Liquid lens: one glass blob per group that flows between items.
      const g = cls.contains("no-motion") ? null : t.closest<HTMLElement>(LENS_GROUP);
      const item = g ? t.closest<HTMLElement>(LENS_ITEM) : null;
      if (lensGroup && lensGroup !== g) hideLens(lensGroup);
      lensGroup = g;
      if (g && item && g.contains(item)) moveLens(g, item);
      else if (g) hideLens(g);

      const m = cls.contains("no-magnet") || cls.contains("no-motion") ? null : t.closest<HTMLElement>(MAGNET);
      if (magEl && magEl !== m) magEl.style.translate = "";
      magEl = m;
      if (m && !(m as HTMLButtonElement).disabled) {
        const r = m.getBoundingClientRect();
        const dx = Math.max(-MAX, Math.min(MAX, (e.clientX - (r.left + r.width / 2)) * PULL));
        const dy = Math.max(-MAX, Math.min(MAX, (e.clientY - (r.top + r.height / 2)) * PULL));
        m.style.translate = `${dx.toFixed(1)}px ${dy.toFixed(1)}px`;
      }
    },
    { passive: true },
  );
  document.addEventListener("pointerleave", () => {
    if (magEl) magEl.style.translate = "";
    magEl = null;
    if (lensGroup) hideLens(lensGroup);
    lensGroup = null;
  });
}

function lensOf(g: HTMLElement) {
  let l = g.querySelector<HTMLElement>(":scope > .lens");
  if (!l) {
    l = document.createElement("div");
    l.className = "lens";
    if (getComputedStyle(g).position === "static") g.style.position = "relative";
    g.prepend(l);
  }
  return l;
}

function moveLens(g: HTMLElement, item: HTMLElement) {
  const l = lensOf(g);
  const gr = g.getBoundingClientRect();
  const r = item.getBoundingClientRect();
  const first = !l.classList.contains("on");
  // Appear in place the first time, then flow from item to item.
  if (first) l.style.transition = "none";
  l.style.transform = `translate(${r.left - gr.left + g.scrollLeft}px, ${r.top - gr.top + g.scrollTop}px)`;
  l.style.width = `${r.width}px`;
  l.style.height = `${r.height}px`;
  l.style.borderRadius = getComputedStyle(item).borderRadius;
  if (first) {
    void l.offsetWidth;
    l.style.transition = "";
  }
  l.classList.add("on");
}

function hideLens(g: HTMLElement) {
  g.querySelector(":scope > .lens")?.classList.remove("on");
}
