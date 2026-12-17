import { useEffect, useMemo, useState } from "react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { api, accountName, compact, errText, type GameDetail, type PrivateServer, type Server } from "../api";
import { Icon, Spinner, useApp } from "../ui";

type Sort = "full" | "empty" | "ping";

export default function Game({ placeId }: { placeId: number }) {
  const { play, toast, launching, selected, go, accounts, setAmbient } = useApp();
  const main = accounts.find((a) => a.is_main && a.valid);
  const [privates, setPrivates] = useState<PrivateServer[] | null>(null);
  const [g, setG] = useState<GameDetail | null>(null);
  const [fav, setFav] = useState(false);
  const [servers, setServers] = useState<Server[]>([]);
  const [next, setNext] = useState<string | null>(null);
  const [loadingServers, setLoadingServers] = useState(false);
  const [sort, setSort] = useState<Sort>("full");

  useEffect(() => {
    api
      .game(placeId)
      .then((d) => {
        setG(d);
        setAmbient(d.banner ?? d.icon);
      })
      .catch((e) => toast(errText(e), "bad"));
    api.library().then((l) => setFav(l.favorites.some((f) => f.place_id === placeId)));
    loadServers(null);
    setPrivates(null);
    api.privateServers(placeId).then(setPrivates).catch(() => setPrivates([]));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [placeId]);

  const loadServers = async (cursor: string | null) => {
    setLoadingServers(true);
    try {
      const p = await api.servers(placeId, cursor);
      setServers((s) => (cursor ? [...s, ...p.servers] : p.servers));
      setNext(p.next);
    } catch (e) {
      toast(errText(e), "bad");
    } finally {
      setLoadingServers(false);
    }
  };

  const sorted = useMemo(() => {
    const s = [...servers];
    if (sort === "full") s.sort((a, b) => b.playing - a.playing);
    if (sort === "empty") s.sort((a, b) => a.playing - b.playing);
    if (sort === "ping") s.sort((a, b) => (a.ping ?? 9999) - (b.ping ?? 9999));
    return s;
  }, [servers, sort]);

  const toggleFav = async () => {
    if (!g) return;
    await api.setFavorite({ place_id: g.place_id, universe_id: g.universe_id, name: g.name, icon: g.icon, at: 0 }, !fav);
    setFav(!fav);
  };

  const joinServer = (s: Server) => play({ kind: "server", place_id: placeId, job_id: s.id });
  const smallest = () => {
    const s = [...servers].filter((x) => x.playing > 0).sort((a, b) => a.playing - b.playing)[0];
    if (s) joinServer(s);
    else toast("No servers to pick from yet", "bad");
  };

  return (
    <div className="page">
      <button className="btn ghost sm" style={{ marginBottom: 14, marginLeft: -10 }} onClick={() => go({ page: "discover" })}>
        <Icon name="back" size={14} /> Back
      </button>

      <div className="hero">
        {g?.banner ? <img src={g.banner} alt="" /> : <div className="skeleton" style={{ position: "absolute", inset: 0 }} />}
        <div className="hero-body">
          <div className="hero-icon">{g?.icon && <img src={g.icon} alt="" />}</div>
          <div style={{ flex: 1, minWidth: 0 }}>
            <h1 style={{ fontSize: 26 }}>{g?.name ?? "\u00a0"}</h1>
            <div className="muted">{g ? `by ${g.creator}` : "\u00a0"}</div>
            {g && (
              <div className="stats">
                <span><b>{compact(g.playing)}</b>playing</span>
                <span><b>{compact(g.visits)}</b>visits</span>
                <span><b>{compact(g.favorites)}</b>favorites</span>
                <span><b>{g.max_players}</b>per server</span>
              </div>
            )}
          </div>
          <div className="flex">
            <button className={"icon-btn" + (fav ? " on" : "")} title={fav ? "Unfavorite" : "Favorite"} onClick={toggleFav}>
              <Icon name={fav ? "starFill" : "star"} size={18} />
            </button>
            <button
              className="icon-btn"
              title="Open on roblox.com"
              onClick={() => openUrl(`https://www.roblox.com/games/${placeId}`)}
            >
              <Icon name="link" size={18} />
            </button>
            <button className="btn primary lg" disabled={launching} onClick={() => play({ kind: "game", place_id: placeId })}>
              {launching ? <Spinner /> : <Icon name="play" size={14} />}
              {selected.length > 1 ? `Play ×${selected.length}` : "Play"}
            </button>
          </div>
        </div>
      </div>

      {g?.description && <div className="desc">{g.description}</div>}

      {main && privates && privates.length > 0 && (
        <>
          <h2 style={{ marginTop: 28 }}>Private servers · {accountName(main)}</h2>
          <div className="panel rows">
            {privates.map((p) => (
              <div className="row" key={p.id}>
                <div className="bar"><i style={{ width: `${(p.playing / Math.max(1, p.max_players)) * 100}%` }} /></div>
                <div style={{ width: 70 }}>{p.playing}/{p.max_players}</div>
                <div className="grow">
                  <div className="title">{p.name || "Private server"}</div>
                  <div className="hint">Owned by {p.owner}</div>
                </div>
                <button
                  className="btn sm"
                  disabled={launching || !p.access_code}
                  title={p.access_code ? undefined : "Roblox didn't share an invite code for this server"}
                  onClick={() => p.access_code && play({ kind: "private_access", place_id: placeId, access_code: p.access_code })}
                >
                  Join
                </button>
              </div>
            ))}
          </div>
        </>
      )}

      <div className="flex" style={{ justifyContent: "space-between", marginTop: 28, marginBottom: 12 }}>
        <h2 style={{ margin: 0 }}>Servers</h2>
        <div className="flex">
          <div className="seg">
            {(["full", "empty", "ping"] as Sort[]).map((s) => (
              <button key={s} className={sort === s ? "on" : ""} onClick={() => setSort(s)}>
                {s === "full" ? "Most players" : s === "empty" ? "Fewest players" : "Best ping"}
              </button>
            ))}
          </div>
          <button className="btn sm" onClick={smallest} disabled={!servers.length}>
            <Icon name="bolt" size={14} /> Join smallest
          </button>
          <button className="icon-btn" title="Refresh" onClick={() => loadServers(null)}>
            <Icon name="refresh" />
          </button>
        </div>
      </div>

      <div className="panel rows">
        {sorted.map((s) => (
          <div className="row" key={s.id}>
            <div className="bar"><i style={{ width: `${(s.playing / Math.max(1, s.max_players)) * 100}%` }} /></div>
            <div style={{ width: 70 }}>{s.playing}/{s.max_players}</div>
            <div className="grow hint">
              {s.ping != null && <span style={{ marginRight: 14 }}>{Math.round(s.ping)} ms</span>}
              {s.fps != null && <span>{Math.round(s.fps)} fps</span>}
            </div>
            <button className="icon-btn" title="Copy join link" onClick={() => {
              navigator.clipboard.writeText(`https://www.roblox.com/games/start?placeId=${placeId}&gameInstanceId=${s.id}`);
              toast("Join link copied", "good");
            }}>
              <Icon name="link" size={14} />
            </button>
            <button className="btn sm" disabled={launching} onClick={() => joinServer(s)}>Join</button>
          </div>
        ))}
        {!loadingServers && servers.length === 0 && <div className="row muted">No public servers right now.</div>}
        {loadingServers && <div className="row"><Spinner /></div>}
      </div>
      {next && !loadingServers && (
        <button className="btn mt" onClick={() => loadServers(next)}>Load more servers</button>
      )}
    </div>
  );
}
