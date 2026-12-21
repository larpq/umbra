import { useEffect, useState } from "react";
import { api, accountName, errText, type Account, type Friend, type SetsView } from "../api";
import { Avatar, Icon, Spinner, useApp } from "../ui";

export default function Accounts() {
  const { accounts, reloadAccounts, toast, go, play, selected, setSelected } = useApp();
  const [busy, setBusy] = useState(false);
  const [checking, setChecking] = useState(false);
  const [cookieOpen, setCookieOpen] = useState(false);
  const [removing, setRemoving] = useState<Account | null>(null);
  const [friendsOf, setFriendsOf] = useState<Account | null>(null);
  const [befriendOpen, setBefriendOpen] = useState(false);
  const [befriending, setBefriending] = useState(false);

  const [sets, setSets] = useState<SetsView | null>(null);
  const [naming, setNaming] = useState<null | { id: number | null; name: string }>(null);
  useEffect(() => {
    api.sets().then(setSets).catch(() => {});
  }, []);
  const active = sets?.sets.find((x) => x.id === sets.active);

  const setAction = async (f: () => Promise<SetsView>, msg?: string) => {
    try {
      setSets(await f());
      await reloadAccounts();
      if (msg) toast(msg, "good");
    } catch (e) {
      toast(errText(e), "bad");
    }
  };

  const saveName = async () => {
    if (!naming) return;
    const name = naming.name.trim();
    if (!name) return setNaming(null);
    await setAction(
      () => (naming.id == null ? api.createSet(name) : api.renameSet(naming.id, name)),
      naming.id == null ? `Made "${name}". Connect that VPN, then sign in to each account here.` : undefined,
    );
    setNaming(null);
  };

  const befriend = async () => {
    setBefriending(true);
    try {
      const r = await api.befriend();
      if (r.made) toast(`${r.made} new friendship${r.made > 1 ? "s" : ""} between your accounts`, "good");
      else if (!r.failed.length) toast("All your accounts are already friends", "good");
      r.failed.slice(0, 3).forEach((f) => toast(f, "bad"));
      setBefriendOpen(false);
    } catch (e) {
      toast(errText(e), "bad");
    } finally {
      setBefriending(false);
    }
  };

  const signIn = async () => {
    setBusy(true);
    try {
      const id = await api.signIn();
      await reloadAccounts();
      if (!selected.includes(id)) setSelected([...selected, id]);
      toast("Account added", "good");
    } catch (e) {
      const msg = errText(e);
      if (!msg.includes("closed")) toast(msg, "bad");
    } finally {
      setBusy(false);
    }
  };

  const check = async () => {
    setChecking(true);
    try {
      await api.checkAccounts();
      await reloadAccounts();
      toast("Sessions checked", "good");
    } catch (e) {
      toast(errText(e), "bad");
    } finally {
      setChecking(false);
    }
  };

  return (
    <div className="page">
      <div className="page-head">
        <div>
          <h1>Accounts</h1>
          <div className="sub">Sessions are encrypted with Windows and never leave this PC.</div>
        </div>
        <div className="flex">
          <button className="btn ghost" onClick={check} disabled={checking || !accounts.length}>
            {checking ? <Spinner /> : <Icon name="refresh" />} Check sessions
          </button>
          <button className="btn" onClick={() => setBefriendOpen(true)} disabled={accounts.filter((a) => a.valid).length < 2}>
            <Icon name="users" /> Add each other
          </button>
          <button className="btn" onClick={() => setCookieOpen(true)}>Use cookie</button>
          <button className="btn primary" onClick={signIn} disabled={busy}>
            {busy ? <Spinner /> : <Icon name="plus" />} {busy ? "Waiting for sign-in…" : "Sign in"}
          </button>
        </div>
      </div>

      <div className="panel toolbar sets-bar">
        <span className="toolbar-label" title="Each set keeps its own sign-in for every account, so switching VPNs doesn't expire them. Switch to the set that matches the VPN you're on.">
          Alt set
        </span>
        <div className="seg">
          {sets?.sets.map((x) => (
            <button key={x.id} className={x.id === sets.active ? "on" : ""} onClick={() => x.id !== sets.active && setAction(() => api.switchSet(x.id), `Switched to ${x.name}`)}>
              {x.name}
            </button>
          ))}
        </div>
        {naming ? (
          <input
            className="input"
            autoFocus
            style={{ width: 180 }}
            placeholder="VPN location, like Germany"
            value={naming.name}
            onChange={(e) => setNaming({ ...naming, name: e.target.value })}
            onBlur={saveName}
            onKeyDown={(e) => {
              if (e.key === "Enter") saveName();
              if (e.key === "Escape") setNaming(null);
            }}
          />
        ) : (
          <>
            <button className="btn sm ghost" onClick={() => setNaming({ id: null, name: "" })}>
              <Icon name="plus" /> New set
            </button>
            {active && active.id !== 0 && (
              <>
                <button className="btn sm ghost icon-only" title="Rename this set" onClick={() => setNaming({ id: active.id, name: active.name })}>
                  <Icon name="edit" />
                </button>
                <button
                  className="btn sm ghost icon-only"
                  title="Delete this set and its sign-ins"
                  onClick={() => setAction(() => api.deleteSet(active.id), `Deleted ${active.name}`)}
                >
                  <Icon name="trash" />
                </button>
              </>
            )}
          </>
        )}
        {sets && sets.sets.length > 1 && (
          <span className="muted" style={{ marginLeft: "auto", fontSize: 12 }}>
            {accounts.filter((a) => a.signed_in).length} of {accounts.length} signed in here
          </span>
        )}
      </div>

      {accounts.length === 0 ? (
        <div className="empty">
          <Icon name="person" size={28} />
          No accounts yet. Sign in with Roblox's own login page in a private window.
          <button className="btn primary" onClick={signIn} disabled={busy}>Sign in</button>
        </div>
      ) : (
        <div className="panel rows">
          {accounts.map((a, i) => (
            <AccountRow
              key={a.user_id}
              a={a}
              first={i === 0}
              last={i === accounts.length - 1}
              onMove={async (d) => {
                await api.moveAccount(a.user_id, i + d);
                reloadAccounts();
              }}
              onRemove={() => setRemoving(a)}
              onFriends={() => setFriendsOf(a)}
              onOutfits={() => go({ page: "avatar", userId: a.user_id })}
              onSignInAgain={signIn}
            />
          ))}
        </div>
      )}

      {cookieOpen && <CookieModal onClose={() => setCookieOpen(false)} />}

      {befriendOpen && (
        <div className="modal-bg" onClick={() => !befriending && setBefriendOpen(false)}>
          <div className="modal" onClick={(e) => e.stopPropagation()}>
            <h1 style={{ fontSize: 17 }}>Make all your accounts friends?</h1>
            <p>
              Each of your {accounts.filter((a) => a.valid).length} signed-in accounts sends a friend request to the others,
              and the other account accepts it right away. Pairs that are already friends are skipped.
            </p>
            <div className="flex" style={{ justifyContent: "flex-end" }}>
              <button className="btn ghost" disabled={befriending} onClick={() => setBefriendOpen(false)}>Cancel</button>
              <button className="btn primary" disabled={befriending} onClick={befriend}>
                {befriending ? <Spinner /> : "Add each other"}
              </button>
            </div>
          </div>
        </div>
      )}

      {removing && (
        <div className="modal-bg" onClick={() => setRemoving(null)}>
          <div className="modal" onClick={(e) => e.stopPropagation()}>
            <h1 style={{ fontSize: 17 }}>Remove {accountName(removing)}?</h1>
            <p>Umbra forgets this session. Your Roblox account itself is untouched.</p>
            <div className="flex" style={{ justifyContent: "flex-end" }}>
              <button className="btn ghost" onClick={() => setRemoving(null)}>Cancel</button>
              <button
                className="btn primary"
                onClick={async () => {
                  await api.removeAccount(removing.user_id);
                  setRemoving(null);
                  reloadAccounts();
                }}
              >
                Remove
              </button>
            </div>
          </div>
        </div>
      )}

      {friendsOf && <FriendsModal account={friendsOf} onClose={() => setFriendsOf(null)} onJoin={(f) => {
        setFriendsOf(null);
        play({ kind: "follow", user_id: f.user_id }, [friendsOf.user_id]);
      }} />}
    </div>
  );
}

function AccountRow(props: {
  a: Account;
  first: boolean;
  last: boolean;
  onMove: (d: number) => void;
  onRemove: () => void;
  onFriends: () => void;
  onOutfits: () => void;
  onSignInAgain: () => void;
}) {
  const { a } = props;
  const { reloadAccounts } = useApp();
  const [editing, setEditing] = useState(false);
  const [alias, setAlias] = useState(a.alias ?? "");

  const save = async () => {
    await api.setAlias(a.user_id, alias || null);
    setEditing(false);
    reloadAccounts();
  };

  return (
    <div className="row">
      <Avatar src={a.headshot} size={40} />
      <div className="grow">
        {editing ? (
          <input
            autoFocus
            className="input"
            style={{ height: 30, width: 220 }}
            placeholder={a.display_name}
            value={alias}
            onChange={(e) => setAlias(e.target.value)}
            onBlur={save}
            onKeyDown={(e) => {
              if (e.key === "Enter") save();
              if (e.key === "Escape") setEditing(false);
            }}
          />
        ) : (
          <div className="title flex" style={{ gap: 8 }}>
            {accountName(a)}
            {a.is_main && <span className="main-tag">Main</span>}
            {!a.signed_in ? <span className="badge">Not signed in on this set</span> : !a.valid && <span className="badge bad">Session expired</span>}
          </div>
        )}
        <div className="hint">
          @{a.username} · {a.user_id}
          {a.last_used ? ` · last played ${ago(a.last_used)}` : ""}
        </div>
      </div>
      {!a.valid && <button className="btn sm" onClick={props.onSignInAgain}>{a.signed_in ? "Sign in again" : "Sign in here"}</button>}
      {!a.is_main && (
        <button className="btn sm ghost" title="Your main account joins first, shows its recently played games and private servers"
          onClick={async () => { await api.setMain(a.user_id); reloadAccounts(); }}>
          Make main
        </button>
      )}
      <button className="btn sm" onClick={props.onFriends} disabled={!a.valid}>Friends</button>
      <button className="btn sm" onClick={props.onOutfits} disabled={!a.valid}>Outfits</button>
      <button className="icon-btn" title="Rename" onClick={() => setEditing(true)}><Icon name="edit" size={14} /></button>
      <button className="icon-btn" title="Move up" disabled={props.first} onClick={() => props.onMove(-1)}><Icon name="up" size={14} /></button>
      <button className="icon-btn" title="Move down" disabled={props.last} onClick={() => props.onMove(1)}><Icon name="down" size={14} /></button>
      <button className="icon-btn" title="Remove" onClick={props.onRemove}><Icon name="trash" size={14} /></button>
    </div>
  );
}

function CookieModal({ onClose }: { onClose: () => void }) {
  const { reloadAccounts, toast } = useApp();
  const [v, setV] = useState("");
  const [busy, setBusy] = useState(false);
  return (
    <div className="modal-bg" onClick={onClose}>
      <div className="modal" onClick={(e) => e.stopPropagation()}>
        <h1 style={{ fontSize: 17 }}>Add with a session cookie</h1>
        <p>
          Paste the .ROBLOSECURITY value of one of your own accounts. It is checked with Roblox, then encrypted on this PC.
          Never paste a cookie someone else sent you.
        </p>
        <input className="input" type="password" autoFocus placeholder="_|WARNING:-DO-NOT-SHARE-THIS…" value={v} onChange={(e) => setV(e.target.value)} />
        <div className="flex" style={{ justifyContent: "flex-end" }}>
          <button className="btn ghost" onClick={onClose}>Cancel</button>
          <button
            className="btn primary"
            disabled={!v.trim() || busy}
            onClick={async () => {
              setBusy(true);
              try {
                await api.addCookie(v);
                await reloadAccounts();
                toast("Account added", "good");
                onClose();
              } catch (e) {
                toast(errText(e), "bad");
              } finally {
                setBusy(false);
              }
            }}
          >
            {busy ? <Spinner /> : "Add"}
          </button>
        </div>
      </div>
    </div>
  );
}

function FriendsModal({ account, onClose, onJoin }: { account: Account; onClose: () => void; onJoin: (f: Friend) => void }) {
  const { toast } = useApp();
  const [list, setList] = useState<Friend[] | null>(null);
  useEffect(() => {
    api.friends(account.user_id).then(setList).catch((e) => {
      toast(errText(e), "bad");
      setList([]);
    });
  }, [account.user_id, toast]);
  return (
    <div className="modal-bg" onClick={onClose}>
      <div className="modal" style={{ width: 520 }} onClick={(e) => e.stopPropagation()}>
        <h1 style={{ fontSize: 17 }}>{accountName(account)}'s friends online</h1>
        <div className="panel rows" style={{ maxHeight: 420, overflowY: "auto" }}>
          {list === null && <div className="row"><Spinner /></div>}
          {list?.length === 0 && <div className="row muted">Nobody is online right now.</div>}
          {list?.map((f) => (
            <div className="row" key={f.user_id}>
              <Avatar src={f.headshot} size={32} />
              <div className="grow">
                <div className="title">{f.display_name || f.name}</div>
                <div className="hint flex" style={{ gap: 6 }}>
                  <span className={"dot" + (f.presence === 2 ? " good" : f.presence === 1 ? " warn" : "")} />
                  {f.presence === 2 ? f.location || "In a game" : f.presence === 3 ? "In Studio" : "Online"}
                </div>
              </div>
              {f.presence === 2 && <button className="btn sm" onClick={() => onJoin(f)}>Join</button>}
            </div>
          ))}
        </div>
        <div className="flex" style={{ justifyContent: "flex-end" }}>
          <button className="btn ghost" onClick={onClose}>Close</button>
        </div>
      </div>
    </div>
  );
}

function ago(t: number) {
  const s = Date.now() / 1000 - t;
  if (s < 60) return "just now";
  if (s < 3600) return `${Math.floor(s / 60)}m ago`;
  if (s < 86400) return `${Math.floor(s / 3600)}h ago`;
  return `${Math.floor(s / 86400)}d ago`;
}
