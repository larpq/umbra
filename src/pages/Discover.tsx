import { useEffect, useRef, useState } from "react";
import { api, compact, errText, type GameCard } from "../api";
import { Icon, useApp } from "../ui";
import { GameTile, SkeletonGrid } from "./shared";

export default function Discover({ initial }: { initial?: string }) {
  const { toast } = useApp();
  const [q, setQ] = useState(initial ?? sessionStorage.getItem("lastSearch") ?? "");
  const [results, setResults] = useState<GameCard[] | null>(null);
  const [loading, setLoading] = useState(false);
  const seq = useRef(0);

  const run = async (query: string) => {
    sessionStorage.setItem("lastSearch", query);
    if (!query.trim()) {
      setResults(null);
      return;
    }
    const n = ++seq.current;
    setLoading(true);
    try {
      const r = await api.search(query);
      if (n === seq.current) setResults(r);
    } catch (e) {
      if (n === seq.current) toast(errText(e), "bad");
    } finally {
      if (n === seq.current) setLoading(false);
    }
  };

  useEffect(() => {
    const t = setTimeout(() => run(q), 350);
    return () => clearTimeout(t);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [q]);

  return (
    <div className="page">
      <div className="page-head">
        <h1>Discover</h1>
      </div>
      <div className="search">
        <Icon name="search" />
        <input
          autoFocus
          className="input"
          placeholder="Search games, or paste a place ID or game link"
          value={q}
          onChange={(e) => setQ(e.target.value)}
        />
      </div>

      <div className="mt">
        {loading && !results ? (
          <SkeletonGrid />
        ) : results && results.length === 0 ? (
          <div className="empty">No games found for “{q}”.</div>
        ) : results ? (
          <div className="grid" style={{ opacity: loading ? 0.5 : 1, transition: "opacity .15s" }}>
            {results.map((g) => {
              const votes = g.likes + g.dislikes;
              return (
                <GameTile
                  key={g.universe_id}
                  placeId={g.place_id}
                  name={g.name}
                  icon={g.icon}
                  meta={
                    <>
                      <span>{compact(g.playing)} playing</span>
                      {votes > 0 && <span>{Math.round((g.likes / votes) * 100)}%</span>}
                    </>
                  }
                />
              );
            })}
          </div>
        ) : (
          <div className="empty">Type to search every Roblox experience.</div>
        )}
      </div>
    </div>
  );
}
