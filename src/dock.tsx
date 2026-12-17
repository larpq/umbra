import { useEffect, useRef, useState } from "react";
import { Icon } from "./ui";

export type DockItem = { id: string; label: string; icon: string; badge?: number };

const TILE = 44; // icon tile size
const GAP = 10;
const PAD = 12;
const H = 64; // dock height
const RISE = 18; // how far the glass bulges up under the cursor
const SIGMA = 34; // width of the bulge
const TOP_ROOM = 34; // space above the dock for the bulge and magnified icons

/**
 * Floating liquid-glass dock. The glass swells up under the cursor and the
 * icons near it grow, both on a spring so it feels fluid.
 */
export function Dock({ items, active, onPick, liquid = true }: { items: DockItem[]; active: string; onPick: (id: string) => void; liquid?: boolean }) {
  const liquidRef = useRef(liquid);
  liquidRef.current = liquid;
  const width = PAD * 2 + items.length * TILE + (items.length - 1) * GAP;
  const glassRef = useRef<HTMLDivElement>(null);
  const strokeRef = useRef<SVGPathElement>(null);
  const tileRefs = useRef<(HTMLButtonElement | null)[]>([]);
  const wrapRef = useRef<HTMLDivElement>(null);
  const [hover, setHover] = useState<number | null>(null);

  // Animated state lives in refs so the spring runs without re-rendering.
  const target = useRef({ x: width / 2, h: 0 });
  const cur = useRef({ x: width / 2, h: 0, vx: 0, vh: 0 });

  useEffect(() => {
    let raf = 0;
    const centers = items.map((_, i) => PAD + i * (TILE + GAP) + TILE / 2);
    const step = () => {
      const c = cur.current;
      const t = target.current;
      // Critically-damped-ish spring.
      c.vx += (t.x - c.x) * 0.18;
      c.vx *= 0.62;
      c.x += c.vx;
      c.vh += (t.h - c.h) * 0.16;
      c.vh *= 0.6;
      c.h += c.vh;

      const d = shape(width, c.x, c.h);
      if (glassRef.current) glassRef.current.style.clipPath = `path("${d}")`;
      if (strokeRef.current) strokeRef.current.setAttribute("d", d);

      const k = c.h / RISE; // 0..1 hover strength
      tileRefs.current.forEach((el, i) => {
        if (!el) return;
        const dx = centers[i] - c.x;
        const g = Math.exp(-(dx * dx) / (2 * 52 * 52)) * k;
        const s = 1 + 0.32 * g;
        el.style.transform = `translate(${-dx * 0.04 * g}px, ${-14 * g}px) scale(${s})`;
      });
      raf = requestAnimationFrame(step);
    };
    raf = requestAnimationFrame(step);
    return () => cancelAnimationFrame(raf);
  }, [items, width]);

  const move = (e: React.PointerEvent) => {
    const r = wrapRef.current!.getBoundingClientRect();
    target.current.x = Math.min(width - H / 2, Math.max(H / 2, e.clientX - r.left));
    target.current.h = liquidRef.current ? RISE : 0;
  };
  const leave = () => {
    target.current.h = 0;
    setHover(null);
  };

  return (
    <div className="dock-wrap" style={{ width, height: H + TOP_ROOM }} ref={wrapRef} onPointerMove={move} onPointerLeave={leave}>
      <div className="dock-glass" ref={glassRef} />
      <svg className="dock-stroke" width={width} height={H + TOP_ROOM}>
        <defs>
          <linearGradient id="dockStroke" x1="0" y1="0" x2="0" y2="1">
            <stop offset="0" stopColor="rgba(255,255,255,0.32)" />
            <stop offset="0.5" stopColor="rgba(255,255,255,0.08)" />
            <stop offset="1" stopColor="rgba(255,255,255,0.16)" />
          </linearGradient>
        </defs>
        <path ref={strokeRef} fill="none" stroke="url(#dockStroke)" strokeWidth="1" />
      </svg>
      <div className="dock-items" style={{ top: TOP_ROOM, height: H, padding: `0 ${PAD}px`, gap: GAP }}>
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

/** Capsule outline whose top edge bulges up as a gaussian around `mx`. */
function shape(w: number, mx: number, h: number) {
  const top = TOP_ROOM;
  const r = H / 2;
  const bottom = top + H;
  const taper = (x: number) => {
    const t = Math.min(1, Math.max(0, Math.min(x - r, w - r - x) / SIGMA));
    return t * t * (3 - 2 * t);
  };
  const y = (x: number) => top - h * taper(x) * Math.exp(-((x - mx) ** 2) / (2 * SIGMA * SIGMA));
  let d = `M ${r} ${bottom} A ${r} ${r} 0 0 1 ${r} ${top}`;
  // Blend the bulge into the rounded ends.
  for (let x = r; x <= w - r; x += 4) d += ` L ${x.toFixed(1)} ${y(x).toFixed(2)}`;
  d += ` L ${w - r} ${top} A ${r} ${r} 0 0 1 ${w - r} ${bottom} Z`;
  return d;
}
