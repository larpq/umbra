import { useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { api } from "./api";
import { Icon } from "./ui";

type Stats = { total: number; active: number; cpu: number; ram: number; throttle: boolean; launching: boolean };

const ACTIONS = [
  { id: "tile", icon: "grid", label: "Tile" },
  { id: "focus", icon: "focusGrid", label: "Main focus" },
  { id: "minimize", icon: "minimize", label: "Minimize all" },
  { id: "front", icon: "front", label: "Bring to front" },
  { id: "afk", icon: "wake", label: "Anti-AFK now" },
] as const;

/** The pill at the top centre of the screen. Rust decides when it shows. */
export default function Island() {
  const [open, setOpen] = useState(false);
  const [page, setPage] = useState(0);
  const [stats, setStats] = useState<Stats | null>(null);
  const [banner, setBanner] = useState<string | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const wheelAt = useRef(0);

  useEffect(() => {
    const a = listen<boolean>("island-open", (e) => setOpen(e.payload));
    const b = listen<string>("island-event", (e) => {
      setBanner(e.payload);
      setTimeout(() => setBanner((c) => (c === e.payload ? null : c)), 4500);
    });
    return () => {
      a.then((f) => f());
      b.then((f) => f());
    };
  }, []);

  useEffect(() => {
    if (!open) return;
    const load = () =>
      api.islandStats().then(([total, active, cpu, ram, throttle, launching]) => setStats({ total, active, cpu, ram, throttle, launching })).catch(() => {});
    load();
    const t = setInterval(load, 1000);
    return () => clearInterval(t);
  }, [open]);

  const onWheel = (e: React.WheelEvent) => {
    const t = Date.now();
    if (t - wheelAt.current < 350 || Math.abs(e.deltaY) < 4) return;
    wheelAt.current = t;
    setPage(e.deltaY > 0 ? 1 : 0);
  };

  const run = async (id: (typeof ACTIONS)[number]["id"]) => {
    setBusy(id);
    try {
      await api.islandAction(id);
    } finally {
      setTimeout(() => setBusy(null), 600);
    }
  };

  return (
    <div className={"island" + (open ? " open" : "")} onWheel={onWheel}>
      {banner ? (
        <div className="island-banner">{banner}</div>
      ) : (
        <div className="island-track" style={{ transform: `translateY(${page * -50}%)` }}>
          <div className="island-page">
            <span className={"dot" + (stats && stats.active > 0 ? " good" : "")} />
            <b>{stats ? stats.active : "–"}</b>&nbsp;active
            {stats && stats.total > stats.active && <span className="island-dim">&nbsp;of {stats.total}</span>}
            <span className="island-sep" />
            <span className="island-dim">
              {stats ? `${stats.cpu.toFixed(0)}% cpu · ${(stats.ram / 1024).toFixed(1)} GB` : "…"}
            </span>
            {stats?.launching && <CancelBtn />}
          </div>
          <div className="island-page">
            <button
              className={"island-btn" + (stats?.throttle ? " on" : "")}
              title={stats?.throttle ? "Alt throttle is on" : "Alt throttle is off"}
              aria-label="Alt throttle"
              onClick={() => api.throttleToggle().then((t) => setStats((c) => (c ? { ...c, throttle: t } : c)))}
            >
              <Icon name="bolt" size={17} />
            </button>
            {stats?.launching && <CancelBtn />}
            {ACTIONS.map((a) => (
              <button key={a.id} className={"island-btn" + (busy === a.id ? " busy" : "")} title={a.label} aria-label={a.label} onClick={() => run(a.id)}>
                <Icon name={a.icon} size={17} />
              </button>
            ))}
          </div>
        </div>
      )}
      {!banner && (
        <div className="island-pager" aria-hidden>
          <i className={page === 0 ? "on" : ""} />
          <i className={page === 1 ? "on" : ""} />
        </div>
      )}
    </div>
  );
}

function CancelBtn() {
  return (
    <button className="island-btn cancel" title="Cancel launch" aria-label="Cancel launch" onClick={() => api.cancelLaunch()}>
      <Icon name="x" size={17} />
    </button>
  );
}
