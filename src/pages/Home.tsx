import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { api, errText, type GameRef } from "../api";
import { Icon, useApp } from "../ui";
import { GameTile } from "./shared";

export default function Home() {
  const { accounts, go, play, toast, launching } = useApp();
  const [lib, setLib] = useState<{ favorites: GameRef[]; recents: GameRef[] } | null>(null);
  const [link, setLink] = useState("");

  useEffect(() => {
    const load = () => api.library().then(setLib);
    load();
    const un = listen("library-changed", load);
    return () => {
      un.then((f) => f());
    };
  }, []);

  const quickJoin = async () => {
    if (!link.trim()) return;
    try {
      const target = await api.resolveLink(link);
      await play(target);
      setLink("");
    } catch (e) {
      toast(errText(e), "bad");
    }
  };

  return (
    <div className="page">
      <div className="page-head">
        <div>
          <h1>Home</h1>
          <div className="sub">
            {accounts.length
              ? `${accounts.length} account${accounts.length > 1 ? "s" : ""} ready`
              : "Add a Roblox account to get started"}
          </div>
        </div>
        {!accounts.length && (
          <button className="btn primary" onClick={() => go({ page: "accounts" })}>
            <Icon name="plus" /> Add account
          </button>
        )}
      </div>

      <div className="panel" style={{ padding: 6, display: "flex", gap: 6 }}>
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

      <h2>Jump back in</h2>
      {lib && lib.recents.length === 0 ? (
        <div className="empty">
          Games you play show up here.
          <button className="btn" onClick={() => go({ page: "discover" })}>
            <Icon name="search" /> Find a game
          </button>
        </div>
      ) : (
        <div className="grid">
          {lib?.recents.slice(0, 12).map((g) => <GameTile key={g.place_id} placeId={g.place_id} name={g.name} icon={g.icon} />)}
        </div>
      )}

      <h2>Favorites</h2>
      {lib && lib.favorites.length === 0 ? (
        <div className="empty">Star a game on its page to pin it here.</div>
      ) : (
        <div className="grid">
          {lib?.favorites.map((g) => <GameTile key={g.place_id} placeId={g.place_id} name={g.name} icon={g.icon} />)}
        </div>
      )}
    </div>
  );
}
