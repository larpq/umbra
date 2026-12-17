// Pointer effects shared by the whole UI:
// - a soft spotlight that follows the cursor across glass surfaces
// - buttons that lean ("magnet") toward the cursor and spring back

const SPOT = ".glass, .panel, .btn, .input, .seg, .chip, .picker-btn, .status-pill, .menu, .modal, .outfit, .render";
const MAGNET = ".btn, .play-fab, .icon-btn, .chip, .picker-btn";
const PULL = 0.22; // how far a button follows the cursor
const MAX = 7; // px

let spotEl: HTMLElement | null = null;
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
  });
}
