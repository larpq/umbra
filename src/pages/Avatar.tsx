import { useEffect, useState } from "react";
import { api, accountName, errText, type Outfit } from "../api";
import { Avatar as Head, Icon, Spinner, useApp } from "../ui";

export default function AvatarPage({ userId }: { userId?: number }) {
  const { accounts, toast, go } = useApp();
  const valid = accounts.filter((a) => a.valid);
  const [uid, setUid] = useState<number | undefined>(userId ?? valid[0]?.user_id);
  const [render, setRender] = useState<string | null>(null);
  const [outfits, setOutfits] = useState<Outfit[] | null>(null);
  const [wearing, setWearing] = useState<number | null>(null);
  const [filter, setFilter] = useState("");

  useEffect(() => {
    if (uid == null && valid.length) setUid(valid[0].user_id);
  }, [uid, valid]);

  useEffect(() => {
    if (uid == null) return;
    setOutfits(null);
    setRender(null);
    api.avatar(uid).then(setRender);
    api.outfits(uid).then(setOutfits).catch((e) => {
      toast(errText(e), "bad");
      setOutfits([]);
    });
  }, [uid, toast]);

  const wear = async (o: Outfit) => {
    if (uid == null) return;
    setWearing(o.id);
    try {
      await api.wear(uid, o.id);
      toast(`Now wearing ${o.name}`, "good");
      // Roblox takes a moment to re-render the avatar.
      setTimeout(() => api.avatar(uid).then(setRender), 2500);
    } catch (e) {
      toast(errText(e), "bad");
    } finally {
      setWearing(null);
    }
  };

  if (!valid.length) {
    return (
      <div className="page">
        <h1>Outfits</h1>
        <div className="empty mt">
          Add an account to swap its saved outfits.
          <button className="btn primary" onClick={() => go({ page: "accounts" })}>Add account</button>
        </div>
      </div>
    );
  }

  const shown = (outfits ?? []).filter((o) => o.name.toLowerCase().includes(filter.toLowerCase()));

  return (
    <div className="page">
      <div className="page-head">
        <div>
          <h1>Outfits</h1>
          <div className="sub">Click an outfit to put it on. It applies to the account on Roblox right away.</div>
        </div>
      </div>

      <div className="flex wrap" style={{ marginBottom: 20 }}>
        {valid.map((a) => (
          <button key={a.user_id} className={"chip" + (a.user_id === uid ? " on" : "")}
            style={a.user_id === uid ? { color: "var(--text)", borderColor: "#555" } : undefined}
            onClick={() => setUid(a.user_id)}>
            <Head src={a.headshot} size={16} />
            {accountName(a)}
          </button>
        ))}
      </div>

      <div className="avatar-layout">
        <div>
          <div className="render">{render ? <img src={render} alt="" /> : <Spinner />}</div>
        </div>
        <div>
          <div className="search" style={{ marginBottom: 14 }}>
            <Icon name="search" />
            <input className="input" style={{ height: 36, fontSize: 13 }} placeholder="Filter outfits" value={filter} onChange={(e) => setFilter(e.target.value)} />
          </div>
          {outfits === null ? (
            <div className="grid" style={{ gridTemplateColumns: "repeat(auto-fill, minmax(120px, 1fr))" }}>
              {Array.from({ length: 8 }, (_, i) => <div key={i} className="skeleton" style={{ aspectRatio: "0.85", borderRadius: 10 }} />)}
            </div>
          ) : shown.length === 0 ? (
            <div className="empty">{outfits.length ? "No outfits match." : "This account has no saved outfits. Save some in the Roblox avatar editor."}</div>
          ) : (
            <div className="grid" style={{ gridTemplateColumns: "repeat(auto-fill, minmax(120px, 1fr))" }}>
              {shown.map((o) => (
                <button key={o.id} className={"outfit" + (wearing === o.id ? " busy" : "")} disabled={wearing != null} onClick={() => wear(o)}>
                  <div className="art">{o.thumb && <img src={o.thumb} alt="" loading="lazy" />}</div>
                  <div className="name">{o.name}</div>
                </button>
              ))}
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
