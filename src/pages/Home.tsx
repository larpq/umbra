import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { api, accountName, compact, errText, type GameDetail, type GameRef, type Sort } from "../api";
import { Avatar, Icon, Spinner, useApp } from "../ui";
import { GameTile } from "./shared";

export default function Home() {
  const { accounts, go, play, toast, launching, selected, setAmbient, settings } = useApp();
  const [lib, setLib] = useState<{ favorites: GameRef[]; recents: GameRef[] } | null>(null);
  const [feed, setFeed] = useState<{ personal: Sort[]; popular: Sort[] } | null>(null);
  const [feature, setFeature] = useState<GameDetail | null>(null);
  const [link, setLink] = useState("");
  const main = accounts.find((a) => a.is_main);

  useEffect(() => {
    const load = () => api.library().then(setLib);
    load();
    const un = listen("library-changed", load);
    return () => {
      un.then((f) => f());
    };
  }, []);

  useEffect(() => {
    api.homeFeed().then(setFeed).catch(() => setFeed({ personal: [], popular: [] }));
  }, [main?.user_id]);

  // Roblox's own "recently played" for the main account, falling back to
  // games launched from Umbra.
  const continueRow: { place_id: number; name: string; icon: string | null; playing?: number }[] =
    feed?.personal[0]?.games.map((g) => ({ place_id: g.place_id, name: g.name, icon: g.icon, playing: g.playing })) ??
    lib?.recents ??
    [];

  const top = continueRow[0];
  useEffect(() => {
    if (top) api.game(top.place_id).then(setFeature).catch(() => {});
  }, [top?.place_id]);

  useEffect(() => {
    setAmbient(feature?.banner ?? null);
  }, [feature?.banner, setAmbient]);

  const quickJoin = async () => {
    if (!link.trim()) return;
    try {
      await play(await api.resolveLink(link));
      setLink("");
    } catch (e) {
      toast(errText(e), "bad");
    }
  };

  return (
    <div className="page">
      {feature ? (
        <div className="feature" onClick={() => go({ page: "game", placeId: feature.place_id })}>
          {feature.banner && <img className="bg" src={feature.banner} alt="" />}
          <div className="feature-body">
            <div className="eyebrow">Jump back in{main ? ` · ${accountName(main)}` : ""}</div>
            <h1>{feature.name}</h1>
            <div className="muted">{compact(feature.playing)} playing now</div>
            <div className="flex" style={{ marginTop: 6 }}>
              <button
                className="btn primary lg"
                disabled={launching}
                onClick={(e) => {
                  e.stopPropagation();
                  play({ kind: "game", place_id: feature.place_id });
                }}
              >
                {launching ? <Spinner /> : <Icon name="play" size={14} />}
                {selected.length > 1 ? `Play ×${selected.length}` : "Play"}
              </button>
            </div>
          </div>
        </div>
      ) : (
        <div className="page-head">
          <div>
            <h1>Home</h1>
            <div className="sub">
              {accounts.length ? "Pick something to play" : "Add a Roblox account to get started"}
            </div>
          </div>
          {!accounts.length && (
            <button className="btn primary" onClick={() => go({ page: "accounts" })}>
              <Icon name="plus" /> Add account
            </button>
          )}
        </div>
      )}

      <div className="panel mt" style={{ padding: 6, display: "flex", gap: 6 }}>
        <div className="search" style={{ flex: 1 }}>
          <Icon name="link" />
          <input
            className="input"
            style={{ border: 0, background: "none" }}
            placeholder="Paste a game, server, private server or profile link to join"
            value={link}
            onChange={(e) => setLink(e.target.value)}
            onKeyDown={(e) => e.key === "Enter" && quickJoin()}
          />
        </div>
        <button className="btn primary lg" disabled={!link.trim() || launching} onClick={quickJoin}>
          <Icon name="play" size={14} /> Join
        </button>
      </div>

      {continueRow.length > 1 && (
        <>
          <h2 className="flex" style={{ gap: 8 }}>
            Continue playing
            {main && <Avatar src={main.headshot} size={16} />}
          </h2>
          <div className="rail">
            {continueRow.slice(0, 20).map((g) => (
              <GameTile key={g.place_id} placeId={g.place_id} name={g.name} icon={g.icon} />
            ))}
          </div>
        </>
      )}

      {lib && lib.favorites.length > 0 && (
        <>
          <h2>Favorites</h2>
          <div className="rail">
            {lib.favorites.map((g) => (
              <GameTile key={g.place_id} placeId={g.place_id} name={g.name} icon={g.icon} />
            ))}
          </div>
        </>
      )}

      {feed === null ? (
        <>
          <h2>Popular</h2>
          <div className="rail">
            {Array.from({ length: 8 }, (_, i) => (
              <div key={i} className="skeleton" style={{ aspectRatio: "1", borderRadius: 10 }} />
            ))}
          </div>
        </>
      ) : (
        [...feed.personal.slice(1), ...(settings?.eco_mode ? [] : feed.popular)].map((s) => (
          <section key={s.id}>
            <h2>{s.title}</h2>
            <div className="rail">
              {s.games.slice(0, 30).map((g) => (
                <GameTile
                  key={g.universe_id}
                  placeId={g.place_id}
                  name={g.name}
                  icon={g.icon}
                  meta={<span>{compact(g.playing)} playing</span>}
                />
              ))}
            </div>
          </section>
        ))
      )}
    </div>
  );
}
