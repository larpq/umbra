import type { ReactNode } from "react";
import { Icon, useApp } from "../ui";

export function GameTile({ placeId, name, icon, meta }: { placeId: number; name: string; icon: string | null; meta?: ReactNode }) {
  const { go, play } = useApp();
  return (
    <div className="game" role="button" tabIndex={0} onClick={() => go({ page: "game", placeId })} style={{ cursor: "pointer" }}>
      <div className="art">
        {icon ? <img src={icon} alt="" loading="lazy" /> : <div className="skeleton" style={{ width: "100%", height: "100%" }} />}
        <button
          className="play-fab"
          title="Play"
          onClick={(e) => {
            e.stopPropagation();
            play({ kind: "game", place_id: placeId });
          }}
        >
          <Icon name="play" size={14} />
        </button>
      </div>
      <div className="name" title={name}>{name}</div>
      {meta && <div className="meta">{meta}</div>}
    </div>
  );
}

export function SkeletonGrid({ n = 12 }: { n?: number }) {
  return (
    <div className="grid">
      {Array.from({ length: n }, (_, i) => (
        <div key={i}>
          <div className="skeleton" style={{ aspectRatio: "1", borderRadius: 10 }} />
          <div className="skeleton" style={{ height: 12, borderRadius: 4, marginTop: 10, width: "70%" }} />
        </div>
      ))}
    </div>
  );
}
