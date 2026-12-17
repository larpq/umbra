import { useEffect, useMemo, useState } from "react";
import { api, errText, type Instance } from "../api";
import { Avatar, Icon, Spinner, Toggle, useApp } from "../ui";

export default function Running({ instances }: { instances: Instance[] }) {
  const { accounts, go, toast, settings } = useApp();
  const [, tick] = useState(0);
  const [hopping, setHopping] = useState<string | null>(null);
  useEffect(() => {
    const t = setInterval(() => tick((x) => x + 1), 1000);
    return () => clearInterval(t);
  }, []);

  // Clients in the same game are shown (and hopped) together.
  const groups = useMemo(() => {
    const m = new Map<string, Instance[]>();
    for (const i of instances) {
      const key = "place_id" in i.target ? `p${i.target.place_id}` : `pid${i.pid}`;
      m.set(key, [...(m.get(key) ?? []), i]);
    }
    return [...m.entries()];
  }, [instances]);

  const hop = async (key: string, list: Instance[]) => {
    setHopping(key);
    try {
      const r = await api.serverHop(list.map((i) => i.pid));
      if (r.warning) toast(r.warning, "bad");
      else toast(`Hopping ${list.length} client${list.length > 1 ? "s" : ""} to a new server`, "good");
    } catch (e) {
      toast(errText(e), "bad");
    } finally {
      setHopping(null);
    }
  };

  const [busy, setBusy] = useState<string | null>(null);
  const run = async (key: string, fn: () => Promise<number>, msg: (n: number) => string) => {
    setBusy(key);
    try {
      toast(msg(await fn()), "good");
    } catch (e) {
      toast(errText(e), "bad");
    } finally {
      setBusy(null);
    }
  };

  const idleLimit = (settings?.idle_minutes ?? 15) * 60;

  return (
    <div className="page">
      <div className="page-head">
        <div>
          <h1>Running</h1>
          <div className="sub">{instances.length ? `${instances.length} Roblox client${instances.length > 1 ? "s" : ""} open` : "No clients open"}</div>
        </div>
        {instances.length > 0 && (
          <button className="btn danger" onClick={() => api.killAll()}>
            <Icon name="x" /> Close all
          </button>
        )}
      </div>

      <div className="panel toolbar">
        <span className="toolbar-label">All Roblox windows</span>
        <button className="btn sm" onClick={() => run("afk", api.antiAfkNow, (n) => `Anti-AFK done for ${n} client${n > 1 ? "s" : ""}`)} disabled={busy === "afk"} title="Focuses each client and taps Escape twice so Roblox sees activity, then trims memory">
          <Icon name="wake" /> {busy === "afk" ? "Running…" : "Anti-AFK now"}
        </button>
        <button className="btn sm" onClick={() => run("trim", api.trimClients, (mb) => (mb > 0 ? `Freed ${mb} MB` : "Memory trimmed"))} title="Hands back memory each client isn't using right now">
          <Icon name="ram" /> Trim RAM
        </button>
        <button className="btn sm" onClick={() => run("min", () => api.showClients(true), (n) => `Minimized ${n}`)}>
          <Icon name="minimize" /> Minimize all
        </button>
        <button className="btn sm" onClick={() => run("front", () => api.showClients(false), (n) => `Restored ${n}`)}>
          <Icon name="front" /> Bring to front
        </button>
        <button className="btn sm" onClick={() => run("tile", () => api.tile(false), (n) => `Arranged ${n}`)} title="Even grid on the screen under your mouse">
          <Icon name="grid" /> Tile
        </button>
        <button className="btn sm" onClick={() => run("focus", () => api.tile(true), (n) => `Arranged ${n}`)} title="Main large on the left, alts stacked on the right">
          <Icon name="focusGrid" /> Main focus
        </button>
      </div>

      {instances.length === 0 ? (
        <div className="empty">
          Clients you launch from Umbra appear here, with server hop, idle reminders and auto-rejoin.
          <button className="btn" onClick={() => go({ page: "discover" })}><Icon name="search" /> Find a game</button>
        </div>
      ) : (
        groups.map(([key, list]) => {
          const first = list[0];
          const canHop = "place_id" in first.target && first.target.kind !== "private" && first.target.kind !== "private_access";
          return (
            <section key={key}>
              <div className="flex" style={{ justifyContent: "space-between", margin: "26px 0 12px" }}>
                <div className="flex">
                  {first.place_icon && <img src={first.place_icon} alt="" style={{ width: 28, height: 28, borderRadius: 8 }} />}
                  <h2 style={{ margin: 0 }}>{first.place_name ?? (first.target.kind === "follow" ? "Following a friend" : "Roblox")}</h2>
                </div>
                {canHop && (
                  <button className="btn sm" disabled={hopping !== null} onClick={() => hop(key, list)}
                    title="Close these clients and rejoin them together in a different server">
                    {hopping === key ? <Spinner /> : <Icon name="refresh" size={14} />} Server hop
                  </button>
                )}
              </div>
              <div className="panel rows">
                {list.map((i) => {
                  const a = accounts.find((x) => x.user_id === i.user_id);
                  const idle = Math.max(0, Math.floor(Date.now() / 1000 - i.last_active));
                  const warn = idle >= idleLimit;
                  return (
                    <div className="row" key={i.pid}>
                      <Avatar src={a?.headshot} size={36} />
                      <div className="grow">
                        <div className="title flex" style={{ gap: 8 }}>
                          {i.username}
                          {a?.is_main && <span className="main-tag">Main</span>}
                          {i.low_power && <span className="badge">Low power</span>}
                          {i.muted && <span className="badge">Muted</span>}
                        </div>
                        <div className="hint flex" style={{ gap: 6 }}>
                          <span className={"dot" + (warn ? " warn" : idle < 60 ? " good" : "")} />
                          {idle < 60 ? "Active" : `Idle ${dur(idle)}`} · up {dur(Math.floor(Date.now() / 1000 - i.started_at))}
                        </div>
                      </div>
                      <button
                        className="btn sm ghost icon-only"
                        onClick={() => api.setMuted(i.pid, !i.muted)}
                        title={i.muted ? "Unmute this client" : "Mute this client"}
                        aria-label={i.muted ? "Unmute" : "Mute"}
                      >
                        <Icon name={i.muted ? "mute" : "sound"} />
                      </button>
                      <button className="btn sm ghost" onClick={() => api.focus(i.pid)} title="Bring this client's window to the front">
                        Focus
                      </button>
                      <div className="flex" title="Relaunch into the same place if this client closes or crashes">
                        <span className="muted" style={{ fontSize: 12 }}>Auto-rejoin</span>
                        <Toggle on={i.auto_rejoin} onChange={(v) => api.setRejoin(i.pid, v)} />
                      </div>
                      <button className="btn sm danger" onClick={() => api.kill(i.pid)}>Close</button>
                    </div>
                  );
                })}
              </div>
            </section>
          );
        })
      )}
    </div>
  );
}

function dur(s: number) {
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  return h ? `${h}h ${m}m` : m ? `${m}m` : `${s % 60}s`;
}
