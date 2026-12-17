import { useEffect, useState } from "react";
import { check, type Update } from "@tauri-apps/plugin-updater";
import { relaunch } from "@tauri-apps/plugin-process";
import { getVersion } from "@tauri-apps/api/app";

/** Asks GitHub Releases for a newer signed build. Returns null when up to date. */
export async function findUpdate(): Promise<Update | null> {
  return await check();
}

export async function installUpdate(u: Update, onProgress?: (pct: number) => void) {
  let total = 0;
  let done = 0;
  await u.downloadAndInstall((ev) => {
    if (ev.event === "Started") total = ev.data.contentLength ?? 0;
    if (ev.event === "Progress") {
      done += ev.data.chunkLength;
      if (total) onProgress?.(Math.round((done / total) * 100));
    }
  });
  await relaunch();
}

export function useVersion() {
  const [v, setV] = useState("");
  useEffect(() => {
    getVersion().then(setV).catch(() => {});
  }, []);
  return v;
}

/** A small glass card in the corner when an update is ready. */
export function UpdateBanner({ enabled }: { enabled: boolean }) {
  const [update, setUpdate] = useState<Update | null>(null);
  const [pct, setPct] = useState<number | null>(null);
  const [err, setErr] = useState<string | null>(null);

  useEffect(() => {
    if (!enabled) return;
    const run = () => findUpdate().then(setUpdate).catch(() => {});
    const first = setTimeout(run, 4000);
    const every = setInterval(run, 6 * 60 * 60 * 1000);
    return () => {
      clearTimeout(first);
      clearInterval(every);
    };
  }, [enabled]);

  if (!update) return null;
  return (
    <div className="update-card glass">
      <div className="grow">
        <div className="title">Umbra {update.version} is ready</div>
        <div className="hint">
          {err ? err : pct !== null ? `Downloading ${pct}%` : "Running clients keep playing while it restarts."}
        </div>
      </div>
      {pct === null && (
        <>
          <button className="btn sm ghost" onClick={() => setUpdate(null)}>Later</button>
          <button
            className="btn sm primary"
            onClick={() => {
              setPct(0);
              installUpdate(update, setPct).catch((e) => {
                setErr(String(e));
                setPct(null);
              });
            }}
          >
            Update
          </button>
        </>
      )}
    </div>
  );
}
