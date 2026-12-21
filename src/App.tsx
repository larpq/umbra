import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { listen } from "@tauri-apps/api/event";
import { api, errText, accountName, type Account, type Instance, type Settings, type Target } from "./api";
import { AppCtx, Avatar, Icon, useApp, type Route } from "./ui";
import { UpdateBanner } from "./updater";
import { Dock } from "./dock";
import Home from "./pages/Home";
import Discover from "./pages/Discover";
import Game from "./pages/Game";
import Accounts from "./pages/Accounts";
import AvatarPage from "./pages/Avatar";
import Running from "./pages/Running";
import SettingsPage from "./pages/Settings";

type Toast = { id: number; msg: string; kind: "good" | "bad" | "info" };

const NAV: { page: Route["page"]; label: string; icon: string }[] = [
  { page: "home", label: "Home", icon: "home" },
  { page: "discover", label: "Discover", icon: "search" },
  { page: "accounts", label: "Accounts", icon: "users" },
  { page: "avatar", label: "Outfits", icon: "shirt" },
  { page: "running", label: "Running", icon: "layers" },
  { page: "settings", label: "Settings", icon: "gear" },
];

export default function App() {
  const [route, setRoute] = useState<Route>({ page: "home" });
  const [accounts, setAccounts] = useState<Account[]>([]);
  const [selected, setSelectedRaw] = useState<number[]>(() => {
    try {
      return JSON.parse(localStorage.getItem("selected") || "[]");
    } catch {
      return [];
    }
  });
  const [toasts, setToasts] = useState<Toast[]>([]);
  const [instances, setInstances] = useState<Instance[]>([]);
  const [launching, setLaunching] = useState(false);
  const [multi, setMulti] = useState(false);
  const [ambient, setAmbient] = useState<string | null>(null);
  const [settings, setSettings] = useState<Settings | null>(null);
  const [queue, setQueue] = useState<{ done: number; total: number } | null>(null);

  // Any launch queue (yours, a rejoin, a server hop) shows a bar with Cancel.
  useEffect(() => {
    const a = listen<boolean>("launching", (e) => setQueue(e.payload ? { done: 0, total: 0 } : null));
    const b = listen<[number, number]>("launch-progress", (e) =>
      setQueue((q) => (q ? { done: e.payload[0], total: e.payload[1] } : q)),
    );
    return () => {
      a.then((f) => f());
      b.then((f) => f());
    };
  }, []);

  useEffect(() => {
    api.settings().then(setSettings);
    // The island can change settings (alt throttle) from its own window.
    const un = listen("settings-changed", () => api.settings().then(setSettings));
    return () => {
      un.then((f) => f());
    };
  }, []);

  // Appearance settings become classes on <html> so CSS and fx.ts follow them.
  useEffect(() => {
    if (!settings) return;
    const c = document.documentElement.classList;
    const eco = settings.eco_mode;
    c.toggle("eco", eco);
    c.toggle("no-glass", eco || !settings.glass);
    c.toggle("no-motion", eco || !settings.animations);
    c.toggle("no-magnet", eco || !settings.magnetic);
    c.toggle("no-spot", eco || !settings.spotlight);
    document.documentElement.dataset.accent = settings.accent;
  }, [settings]);

  const updateSettings = useCallback(
    async (patch: Partial<Settings>) => {
      if (!settings) return null;
      const next = { ...settings, ...patch };
      setSettings(next);
      try {
        return await api.saveSettings(next);
      } catch (e) {
        return errText(e);
      }
    },
    [settings],
  );

  const toast = useCallback((msg: string, kind: Toast["kind"] = "info") => {
    const id = Math.random();
    setToasts((t) => [...t.slice(-3), { id, msg, kind }]);
    setTimeout(() => setToasts((t) => t.filter((x) => x.id !== id)), kind === "bad" ? 6000 : 3500);
  }, []);

  const setSelected = useCallback((ids: number[]) => {
    setSelectedRaw(ids);
    localStorage.setItem("selected", JSON.stringify(ids));
  }, []);

  // Switching alt sets (here or from the island) changes every session.
  useEffect(() => {
    const un = listen("set-changed", () => reloadAccountsRef.current?.());
    return () => {
      un.then((f) => f());
    };
  }, []);
  const reloadAccountsRef = useRef<(() => void) | null>(null);

  const reloadAccounts = useCallback(async () => {
    try {
      const list = await api.accounts();
      setAccounts(list);
      setSelectedRaw((sel) => {
        const valid = sel.filter((id) => list.some((a) => a.user_id === id));
        const next = valid.length ? valid : list.length ? [list[0].user_id] : [];
        localStorage.setItem("selected", JSON.stringify(next));
        return next;
      });
    } catch (e) {
      toast(errText(e), "bad");
    }
  }, [toast]);
  reloadAccountsRef.current = reloadAccounts;

  useEffect(() => {
    reloadAccounts();
    api.instances().then(setInstances);
    const refreshStatus = () => api.status().then((s) => setMulti(s.multi_instance_active)).catch(() => {});
    refreshStatus();
    const t = setInterval(refreshStatus, 15000);
    const un = [
      listen<Instance[]>("instances", (e) => setInstances(e.payload)),
      listen<string>("toast", (e) => toast(e.payload)),
    ];
    return () => {
      clearInterval(t);
      un.forEach((p) => p.then((f) => f()));
    };
  }, [reloadAccounts, toast]);

  const play = useCallback(
    async (target: Target, ids?: number[]) => {
      const userIds = ids ?? selected;
      if (!userIds.length) {
        toast(accounts.length ? "Pick an account in the top bar first" : "Add an account first", "bad");
        if (!accounts.length) setRoute({ page: "accounts" });
        return;
      }
      setLaunching(true);
      try {
        const r = await api.launch(userIds, target);
        const ok = r.results.filter((x) => x.ok).length;
        r.results
          .filter((x) => !x.ok)
          .forEach((x) => {
            const a = accounts.find((a) => a.user_id === x.user_id);
            toast(`${a ? accountName(a) : x.user_id}: ${x.error}`, "bad");
          });
        if (r.warning) toast(r.warning, "bad");
        if (ok) toast(ok === 1 ? "Launching Roblox" : `Launching ${ok} clients`, "good");
        reloadAccounts();
      } catch (e) {
        toast(errText(e), "bad");
      } finally {
        setLaunching(false);
      }
    },
    [selected, accounts, toast, reloadAccounts],
  );

  const ctx = useMemo(
    () => ({ accounts, reloadAccounts, selected, setSelected, go: setRoute, toast, play, launching, setAmbient, settings, updateSettings }),
    [accounts, reloadAccounts, selected, setSelected, toast, play, launching, settings, updateSettings],
  );

  const win = getCurrentWindow();

  const activeNav = route.page === "game" ? "discover" : route.page;

  return (
    <AppCtx.Provider value={ctx}>
      <div className="ambient" style={{ opacity: ambient && settings?.ambient !== false && !settings?.eco_mode ? 1 : 0 }}>
        {ambient && settings?.ambient !== false && !settings?.eco_mode && <img key={ambient} src={ambient} alt="" />}
      </div>
      <div className="app">
        <header className="titlebar" data-tauri-drag-region>
          <div className="brand" data-tauri-drag-region>
            <div className="brand-mark" />
            Umbra
          </div>
          <div className="drag" data-tauri-drag-region />
          <div className="status-pill" title="Multi-instance lets several Roblox windows run at once">
            <span className={"dot" + (multi ? " good" : "")} />
            {multi ? "Multi-instance" : "Single instance"}
          </div>
          <PlayAs />
          <div className="winbtns">
            <button className="winbtn" onClick={() => win.minimize()} aria-label="Minimize">
              <Icon name="min" size={14} />
            </button>
            <button className="winbtn" onClick={() => win.toggleMaximize()} aria-label="Maximize">
              <Icon name="max" size={12} />
            </button>
            <button className="winbtn close" onClick={() => win.close()} aria-label="Close">
              <Icon name="x" size={14} />
            </button>
          </div>
        </header>

        <main className="main" key={JSON.stringify(route)}>
          {route.page === "home" && <Home />}
          {route.page === "discover" && <Discover initial={route.query} />}
          {route.page === "game" && <Game placeId={route.placeId} />}
          {route.page === "accounts" && <Accounts />}
          {route.page === "avatar" && <AvatarPage userId={route.userId} />}
          {route.page === "running" && <Running instances={instances} />}
          {route.page === "settings" && <SettingsPage />}
        </main>
      </div>

      <div className="dock-anchor">
        <Dock
          items={NAV.map((n) => ({
            id: n.page,
            label: n.label,
            icon: n.icon,
            badge: n.page === "running" ? instances.length : undefined,
          }))}
          active={activeNav}
          liquid={settings ? settings.glass && settings.dock_magnify && settings.animations && !settings.eco_mode : true}
          onPick={(id) => {
            if (id !== "home" && id !== "discover" && id !== "game") setAmbient(null);
            setRoute({ page: id } as Route);
          }}
        />
      </div>

      <UpdateBanner enabled={settings?.auto_update ?? false} />

      {queue && (
        <div className="launch-bar">
          <span className="spin-dot" />
          {queue.total ? `Launching ${Math.min(queue.done + 1, queue.total)} of ${queue.total}` : "Launching…"}
          <button className="btn sm danger" onClick={() => api.cancelLaunch()}>
            <Icon name="x" /> Cancel
          </button>
        </div>
      )}
      <div className="toasts">
        {toasts.map((t) => (
          <div key={t.id} className={"toast glass " + t.kind}>
            <span className="dot" />
            {t.msg}
          </div>
        ))}
      </div>
    </AppCtx.Provider>
  );
}

function PlayAs() {
  const { accounts, selected, setSelected, go } = useApp();
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    const close = (e: MouseEvent) => {
      if (ref.current && !ref.current.contains(e.target as Node)) setOpen(false);
    };
    window.addEventListener("mousedown", close);
    return () => window.removeEventListener("mousedown", close);
  }, [open]);

  const chosen = accounts.filter((a) => selected.includes(a.user_id));
  const label = !accounts.length
    ? "Add account"
    : chosen.length === 0
      ? "Play as…"
      : chosen.length === 1
        ? accountName(chosen[0])
        : `${chosen.length} accounts`;

  return (
    <div className="picker" ref={ref}>
      <button className="picker-btn" onClick={() => (accounts.length ? setOpen(!open) : go({ page: "accounts" }))}>
        <div className="stack">
          {chosen.slice(0, 3).map((a) => (
            <Avatar key={a.user_id} src={a.headshot} size={22} />
          ))}
          {!chosen.length && <Avatar size={22} />}
        </div>
        <span>{label}</span>
        <Icon name="chevron" size={14} />
      </button>
      {open && (
        <div className="menu">
          {accounts.map((a) => {
            const on = selected.includes(a.user_id);
            return (
              <button
                key={a.user_id}
                className="menu-item"
                onClick={() => setSelected(on ? selected.filter((x) => x !== a.user_id) : [...selected, a.user_id])}
              >
                <span className={"check" + (on ? " on" : "")}>{on && <Icon name="check" size={12} />}</span>
                <Avatar src={a.headshot} size={26} />
                <span className="grow" style={{ flex: 1, minWidth: 0 }}>
                  <div style={{ fontWeight: 500, display: "flex", gap: 6, alignItems: "center" }}>
                    {accountName(a)}
                    {a.is_main && <span className="main-tag">Main</span>}
                  </div>
                  <div className="muted" style={{ fontSize: 11 }}>@{a.username}</div>
                </span>
                {!a.signed_in ? <span className="badge">Not in this set</span> : !a.valid && <span className="badge bad">Expired</span>}
              </button>
            );
          })}
          <div className="menu-foot">
            <button className="btn sm ghost" onClick={() => setSelected(accounts.filter((a) => a.valid).map((a) => a.user_id))}>
              All
            </button>
            <button className="btn sm ghost" onClick={() => setSelected([])}>
              None
            </button>
            <span style={{ flex: 1 }} />
            <button className="btn sm ghost" onClick={() => { setOpen(false); go({ page: "accounts" }); }}>
              Manage
            </button>
          </div>
        </div>
      )}
    </div>
  );
}

