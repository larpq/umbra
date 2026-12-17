import { useEffect, useRef, useState } from "react";
import { Icon } from "./ui";

export type DockItem = { id: string; label: string; icon: string; badge?: number };

const TILE = 44; // icon tile size
const GAP = 10;
const PAD = 12;
const H = 64; // dock height
const R = H / 2; // end radius
const RISE = 16; // how far the glass swells up under the cursor
const SIGMA = 58; // width of the swell and of the magnification
const GROW = 0.34; // extra scale of the icon right under the cursor
const LIFT = 10; // how far that icon rises
const TOP_ROOM = 40; // room above the dock for the swell and raised icons
// Icons spread apart as they grow, so the dock gets wider: room for that.
const SPREAD = GROW * (TILE + GAP) * SIGMA * Math.sqrt(Math.PI / 2) / (TILE + GAP);
const SIDE = Math.ceil(SPREAD) + 4;

const erf = (x: number) => {
  // Abramowitz-Stegun 7.1.26, plenty for animation.
  const s = Math.sign(x);
  const a = Math.abs(x);
  const t = 1 / (1 + 0.3275911 * a);
  const y = 1 - ((((1.061405429 * t - 1.453152027) * t + 1.421413741) * t - 0.284496736) * t + 0.254829592) * t * Math.exp(-a * a);
  return s * y;
};

/**
 * Floating liquid-glass dock. Under the cursor the glass swells up and the
 * icons grow, pushing their neighbours aside instead of overlapping them.
 * Position and swell follow the cursor through a time-based spring, so the
 * motion flows at any frame rate.
 */
export function Dock({ items, active, onPick, liquid = true }: { items: DockItem[]; active: string; onPick: (id: string) => void; liquid?: boolean }) {
  const liquidRef = useRef(liquid);
  liquidRef.current = liquid;
  const base = PAD * 2 + items.length * TILE + (items.length - 1) * GAP;
  const W = base + SIDE * 2;
  const blurRef = useRef<HTMLDivElement>(null);
  const fillRef = useRef<SVGPathElement>(null);
  const strokeRef = useRef<SVGPathElement>(null);
  const sheenRef = useRef<SVGPathElement>(null);
  const tileRefs = useRef<(HTMLButtonElement | null)[]>([]);
  const wrapRef = useRef<HTMLDivElement>(null);
  const [hover, setHover] = useState<number | null>(null);

  // Animated values live in refs so nothing re-renders while they move.
  const target = useRef({ x: W / 2, h: 0 });
  const cur = useRef({ x: W / 2, h: 0, vh: 0 });
  const kick = useRef<() => void>(() => {});

  useEffect(() => {
    let raf = 0;
    let last = performance.now();
    const centers = items.map((_, i) => SIDE + PAD + i * (TILE + GAP) + TILE / 2);

    const draw = () => {
      const c = cur.current;
      const k = c.h / RISE; // 0..1 hover strength
      // Shift of a point at x: the integral of the extra spacing, so space
      // opens up exactly where icons grow.
      const amp = GROW * k * SIGMA * Math.sqrt(Math.PI / 2);
      const shift = (x: number) => amp * erf((x - c.x) / (SIGMA * Math.SQRT2));
      const L = SIDE + shift(SIDE);
      const Rt = SIDE + base + shift(SIDE + base);

      if (blurRef.current) {
        blurRef.current.style.left = `${L}px`;
        blurRef.current.style.width = `${Rt - L}px`;
      }
      const d = outline(L, Rt, c.x, c.h);
      fillRef.current?.setAttribute("d", d);
      sheenRef.current?.setAttribute("d", d);
      strokeRef.current?.setAttribute("d", d);

      tileRefs.current.forEach((el, i) => {
        if (!el) return;
        const dx = centers[i] - c.x;
        const g = Math.exp(-(dx * dx) / (2 * SIGMA * SIGMA)) * k;
        el.style.transform = `translate(${shift(centers[i]).toFixed(2)}px, ${(-LIFT * g).toFixed(2)}px) scale(${(1 + GROW * g).toFixed(4)})`;
      });
    };

    const step = (now: number) => {
      const dt = Math.min(0.05, (now - last) / 1000);
      last = now;
      const c = cur.current;
      const t = target.current;
      // x glides toward the cursor (frame-rate independent smoothing).
      c.x += (t.x - c.x) * (1 - Math.exp(-dt * 14));
      // The swell rises and falls on a soft spring with a little give.
      const stiff = 170;
      const damp = 2 * Math.sqrt(stiff) * 0.72;
      c.vh += ((t.h - c.h) * stiff - c.vh * damp) * dt;
      c.h += c.vh * dt;
      draw();
      const settled = Math.abs(t.x - c.x) < 0.05 && Math.abs(t.h - c.h) < 0.02 && Math.abs(c.vh) < 0.02;
      raf = settled ? 0 : requestAnimationFrame(step);
    };

    kick.current = () => {
      if (!raf) {
        last = performance.now();
        raf = requestAnimationFrame(step);
      }
    };
    draw();
    return () => {
      cancelAnimationFrame(raf);
      raf = 0;
    };
  }, [items, base, W]);

  const move = (e: React.PointerEvent) => {
    const r = wrapRef.current!.getBoundingClientRect();
    const x = Math.min(SIDE + base, Math.max(SIDE, e.clientX - r.left));
    // Entering from rest: start the swell where the cursor is instead of
    // sliding over from wherever it last was.
    if (cur.current.h < 0.5) cur.current.x = x;
    target.current.x = x;
    target.current.h = liquidRef.current ? RISE : 0;
    kick.current();
  };
  const leave = () => {
    target.current.h = 0;
    setHover(null);
    kick.current();
  };

  return (
    <div className="dock-wrap" style={{ width: W, height: H + TOP_ROOM }} ref={wrapRef} onPointerMove={move} onPointerLeave={leave}>
      <div className="dock-blur" ref={blurRef} style={{ top: TOP_ROOM, height: H, left: SIDE, width: base, borderRadius: R }} />
      <svg className="dock-svg" width={W} height={H + TOP_ROOM}>
        <defs>
          <linearGradient id="dockStroke" x1="0" y1="0" x2="0" y2="1">
            <stop offset="0" stopColor="rgba(255,255,255,0.34)" />
            <stop offset="0.5" stopColor="rgba(255,255,255,0.08)" />
            <stop offset="1" stopColor="rgba(255,255,255,0.16)" />
          </linearGradient>
          <linearGradient id="dockSheen" x1="0" y1="0" x2="0" y2="1">
            <stop offset="0" stopColor="rgba(255,255,255,0.13)" />
            <stop offset="0.45" stopColor="rgba(255,255,255,0.02)" />
            <stop offset="1" stopColor="rgba(255,255,255,0.05)" />
          </linearGradient>
        </defs>
        <path ref={fillRef} className="dock-fill" />
        <path ref={sheenRef} className="dock-sheen" />
        <path ref={strokeRef} fill="none" stroke="url(#dockStroke)" strokeWidth="1" />
      </svg>
      <div className="dock-items" style={{ top: TOP_ROOM, height: H, left: SIDE, width: base, padding: `0 ${PAD}px`, gap: GAP }}>
        {items.map((it, i) => (
          <button
            key={it.id}
            ref={(el) => {
              tileRefs.current[i] = el;
            }}
            className={"dock-tile" + (active === it.id ? " on" : "")}
            style={{ width: TILE, height: TILE }}
            onPointerEnter={() => setHover(i)}
            onClick={() => onPick(it.id)}
            aria-label={it.label}
          >
            <Icon name={it.icon} size={19} />
            {it.badge ? <span className="dock-badge">{it.badge}</span> : null}
            <span className="dock-dot" />
            {hover === i && <span className="dock-label">{it.label}</span>}
          </button>
        ))}
      </div>
    </div>
  );
}

/** Capsule from L to Rt whose whole top edge swells up as a gaussian around
 * `mx`, rounded ends included, so the swell can travel all the way to the edges. */
function outline(L: number, Rt: number, mx: number, h: number) {
  const mid = TOP_ROOM + R;
  const cap = (x: number) => {
    const e = Math.min(x - L, Rt - x);
    if (e >= R) return R;
    const u = R - e;
    return Math.sqrt(Math.max(0, R * R - u * u));
  };
  const swell = (x: number) => h * Math.exp(-((x - mx) ** 2) / (2 * SIGMA * SIGMA));
  const pts: string[] = [];
  const n = Math.max(24, Math.ceil((Rt - L) / 3));
  // Ends are sampled more finely so the rounding stays smooth.
  const xs: number[] = [];
  for (let i = 0; i <= 16; i++) xs.push(L + (R * (1 - Math.cos((i / 16) * (Math.PI / 2)))));
  for (let i = 1; i < n; i++) {
    const x = L + R + ((Rt - L - 2 * R) * i) / n;
    xs.push(x);
  }
  for (let i = 16; i >= 0; i--) xs.push(Rt - R * (1 - Math.cos((i / 16) * (Math.PI / 2))));
  for (const x of xs) pts.push(`${x.toFixed(2)} ${(mid - cap(x) - swell(x)).toFixed(2)}`);
  for (let i = xs.length - 1; i >= 0; i--) pts.push(`${xs[i].toFixed(2)} ${(mid + cap(xs[i])).toFixed(2)}`);
  return `M ${pts.join(" L ")} Z`;
}
