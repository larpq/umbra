import { useEffect, useState } from "react";
import { api, type Instance } from "../api";
import { Avatar, Icon, Toggle, useApp } from "../ui";

export default function Running({ instances }: { instances: Instance[] }) {
  const { accounts, go } = useApp();
  const [, tick] = useState(0);
  useEffect(() => {
    const t = setInterval(() => tick((x) => x + 1), 1000);
    return () => clearInterval(t);
  }, []);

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

      {instances.length === 0 ? (
        <div className="empty">
          Clients you launch from Umbra appear here, with auto-rejoin if one crashes.
          <button className="btn" onClick={() => go({ page: "discover" })}><Icon name="search" /> Find a game</button>
        </div>
      ) : (
        <div className="panel rows">
          {instances.map((i) => {
            const a = accounts.find((x) => x.user_id === i.user_id);
            return (
              <div className="row" key={i.pid}>
                <Avatar src={a?.headshot} size={36} />
                <div className="grow">
                  <div className="title">{i.username}</div>
                  <div className="hint">
                    {i.place_name ?? (i.target.kind === "follow" ? "Following a friend" : "Roblox")} · {uptime(i.started_at)} · PID {i.pid}
                  </div>
                </div>
                <div className="flex" title="Relaunch into the same place if this client closes or crashes">
                  <span className="muted" style={{ fontSize: 12 }}>Auto-rejoin</span>
                  <Toggle on={i.auto_rejoin} onChange={(v) => api.setRejoin(i.pid, v)} />
                </div>
                <button className="btn sm danger" onClick={() => api.kill(i.pid)}>Close</button>
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
}

function uptime(t: number) {
  const s = Math.max(0, Math.floor(Date.now() / 1000 - t));
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  return h ? `${h}h ${m}m` : m ? `${m}m ${s % 60}s` : `${s}s`;
}
