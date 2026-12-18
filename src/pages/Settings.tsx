import { type ReactNode, useState } from "react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { api, type Settings } from "../api";
import { Toggle, useApp } from "../ui";
import { findUpdate, installUpdate, useVersion } from "../updater";

const PRESETS: Record<string, Partial<Settings>> = {
  Performance: {
    renderer: "d3d11",
    quality_level: 1,
    msaa: 0,
    texture_quality: null,
    disable_grass: true,
    low_detail_geometry: true,
    pause_voxelizer: false,
  },
  Balanced: {
    renderer: "auto",
    quality_level: null,
    msaa: null,
    texture_quality: null,
    disable_grass: false,
    low_detail_geometry: false,
    pause_voxelizer: false,
  },
  Potato: {
    renderer: "d3d11",
    quality_level: 1,
    msaa: 0,
    texture_quality: 0,
    disable_grass: true,
    low_detail_geometry: true,
    pause_voxelizer: true,
    gray_sky: true,
  },
};

const ACCENTS: [Settings["accent"], string][] = [
  ["mono", "#ffffff"],
  ["ice", "#7cc8ff"],
  ["violet", "#a08cff"],
  ["rose", "#ff86a6"],
  ["mint", "#6fe5b5"],
  ["amber", "#ffc455"],
];

export default function SettingsPage() {
  const { toast, settings: s, updateSettings } = useApp();
  const version = useVersion();
  const [checking, setChecking] = useState(false);

  const checkNow = async () => {
    setChecking(true);
    try {
      const u = await findUpdate();
      if (!u) toast("You're on the latest version", "good");
      else {
        toast(`Installing Umbra ${u.version}…`, "info");
        await installUpdate(u);
      }
    } catch (e) {
      toast(`Couldn't check for updates: ${e}`, "bad");
    } finally {
      setChecking(false);
    }
  };

  if (!s) return <div className="page" />;

  const update = async (patch: Partial<Settings>) => {
    const warn = await updateSettings(patch);
    if (warn) toast(warn, "bad");
  };

  const num = (v: string) => (v === "" ? null : Number(v));

  return (
    <div className="page" style={{ maxWidth: 820 }}>
      <div className="page-head">
        <h1>Settings</h1>
      </div>

      <h2>Appearance</h2>
      <div className="panel rows">
        <Row label="Low-usage mode" help="Makes Umbra itself as light as possible: no glass, blur, glow or animation, and no popular games feed. Background checks (in-game status, rejoins, anti-AFK) keep full speed. With Close to tray on, closing the window fully unloads it; the tray icon's menu still has tiling, minimize, anti-AFK and trim. Stays pure black.">
          <Toggle on={s.eco_mode} onChange={(v) => update({ eco_mode: v })} />
        </Row>
        <Row label="Accent" help="Colour for buttons, toggles and the active dock icon.">
          <div className="flex" style={{ gap: 8 }}>
            {ACCENTS.map(([id, color]) => (
              <button key={id} title={id} className={"swatch" + (s.accent === id ? " on" : "")} style={{ background: color }}
                onClick={() => update({ accent: id })} />
            ))}
          </div>
        </Row>
        <Row label="Liquid glass" help="Frosted glass surfaces and the bulging dock. Off gives flat pure-black panels, which is a little lighter on older PCs.">
          <Toggle on={s.glass} onChange={(v) => update({ glass: v })} />
        </Row>
        <Row label="Animations" help="Page transitions, springy hovers and pop-ins.">
          <Toggle on={s.animations} onChange={(v) => update({ animations: v })} />
        </Row>
        <Row label="Dock bulge and magnify" help="The dock swells toward your cursor and its icons grow.">
          <Toggle on={s.dock_magnify} onChange={(v) => update({ dock_magnify: v })} />
        </Row>
        <Row label="Magnetic buttons" help="Buttons lean toward your cursor.">
          <Toggle on={s.magnetic} onChange={(v) => update({ magnetic: v })} />
        </Row>
        <Row label="Cursor glow" help="A soft light follows your cursor across panels.">
          <Toggle on={s.spotlight} onChange={(v) => update({ spotlight: v })} />
        </Row>
        <Row label="Game art backdrop" help="The current game's art glows blurred behind the page.">
          <Toggle on={s.ambient} onChange={(v) => update({ ambient: v })} />
        </Row>
      </div>

      <h2>Window and reminders</h2>
      <div className="panel rows">
        <Row label="Close to tray" help="The close button hides Umbra to the system tray so it keeps watching your clients. Quit from the tray icon.">
          <Toggle on={s.close_to_tray} onChange={(v) => update({ close_to_tray: v })} />
        </Row>
        <Row label="Automatic updates" help={`Checks for a new version on start and every 6 hours, and offers to install it. You're on ${version || "…"}.`}>
          <div className="flex" style={{ gap: 8 }}>
            <button className="btn sm ghost" onClick={checkNow} disabled={checking}>
              {checking ? "Checking…" : "Check now"}
            </button>
            <Toggle on={s.auto_update} onChange={(v) => update({ auto_update: v })} />
          </div>
        </Row>
        <Row label="Timed anti-AFK" help="Every few minutes, focuses each Roblox client and taps Escape twice so Roblox doesn't disconnect it, then trims memory. You get a 30-second heads-up, and focus returns to what you were using. Run it any time from the Running page.">
          <Toggle on={s.anti_afk_auto} onChange={(v) => update({ anti_afk_auto: v })} />
        </Row>
        {s.anti_afk_auto && (
          <Row label="Anti-AFK every" help="Roblox disconnects idle players after 20 minutes.">
            <select className="input" value={s.anti_afk_minutes} onChange={(e) => update({ anti_afk_minutes: Number(e.target.value) })}>
              {[5, 8, 10, 12, 15, 18].map((n) => <option key={n} value={n}>{n} minutes</option>)}
            </select>
          </Row>
        )}
        <Row label="Idle reminder" help="A Windows notification when a client hasn't had your input for a while. Roblox disconnects idle players after 20 minutes.">
          <Toggle on={s.idle_reminder} onChange={(v) => update({ idle_reminder: v })} />
        </Row>
        {s.idle_reminder && (
          <Row label="Remind after" help="Minutes without input in that client.">
            <select className="input" value={s.idle_minutes} onChange={(e) => update({ idle_minutes: Number(e.target.value) })}>
              {[5, 10, 15, 17, 18].map((m) => <option key={m} value={m}>{m} minutes</option>)}
            </select>
          </Row>
        )}
      </div>

      <h2>Launching</h2>
      <div className="panel rows">
        <Row label="Multi-instance" help="Run several Roblox windows at once. Umbra never modifies the Roblox client to do this.">
          <Toggle on={s.multi_instance} onChange={(v) => update({ multi_instance: v })} />
        </Row>
        <Row label="Delay between accounts" help="Gap between launches when you play with several accounts.">
          <select className="input" value={s.launch_delay_ms} onChange={(e) => update({ launch_delay_ms: Number(e.target.value) })}>
            {[2000, 4000, 6000, 10000, 15000, 30000, 45000, 60000].map((ms) => <option key={ms} value={ms}>{ms / 1000} seconds</option>)}
          </select>
        </Row>
        <Row label="Join together" help="With several accounts, alts launch first and your main last. Once the first client is in a server, everyone after it joins that exact server.">
          <Toggle on={s.follow_main} onChange={(v) => update({ follow_main: v })} />
        </Row>
        <Row label="Low-power alts" help="Accounts other than your main run at low priority in Windows efficiency mode, with trimmed memory, lowest graphics and a low frame rate. Your main keeps your normal settings.">
          <Toggle on={s.low_power_alts} onChange={(v) => update({ low_power_alts: v })} />
        </Row>
        {s.low_power_alts && (
          <Row label="Main runs low too" help="Skip the main account's special treatment: every account, main included, runs at low power with the alt frame rate.">
            <Toggle on={s.all_low} onChange={(v) => update({ all_low: v })} />
          </Row>
        )}
        {s.low_power_alts && !s.all_low && (
          <Row label="Main frame rate" help="Your main launches first with this frame rate. Umbra then locks Roblox's settings file (read-only) with the alt frame rate while alts launch, and unlocks it once every client is closed. While it's locked, Roblox can't save settings you change in-game.">
            <select className="input" value={s.main_fps} onChange={(e) => update({ main_fps: Number(e.target.value) })}>
              {[30, 60, 75, 120, 144, 165, 240].map((f) => <option key={f} value={f}>{f} FPS</option>)}
            </select>
          </Row>
        )}
        {s.low_power_alts && (
          <Row label="Alt frame rate" help="Frame rate cap for alt accounts.">
            <select className="input" value={s.alt_fps} onChange={(e) => update({ alt_fps: Number(e.target.value) })}>
              {[5, 10, 15, 20, 30, 45, 60].map((f) => <option key={f} value={f}>{f} FPS</option>)}
            </select>
          </Row>
        )}
        <Row label="Mute alts" help="Accounts other than your main start muted, through Windows' per-app volume. Unmute any client on the Running page.">
          <Toggle on={s.mute_alts} onChange={(v) => update({ mute_alts: v })} />
        </Row>
        <Row label="Auto-hop" help="When your main's server drops below a player count, move your main and the alts in the same game to a busier server. Checks every 90 seconds, starting 4 minutes after joining.">
          <Toggle on={s.auto_hop} onChange={(v) => update({ auto_hop: v })} />
        </Row>
        {s.auto_hop && (
          <Row label="Hop below" help="Minimum players in your main's server.">
            <select className="input" value={s.auto_hop_min_players} onChange={(e) => update({ auto_hop_min_players: Number(e.target.value) })}>
              {[2, 4, 6, 8, 10, 15, 20].map((n) => <option key={n} value={n}>{n} players</option>)}
            </select>
          </Row>
        )}
        <Row label="Auto-rejoin by default" help="Relaunch a client into the same place if it closes or crashes. You can switch this per client on the Running page.">
          <Toggle on={s.auto_rejoin} onChange={(v) => update({ auto_rejoin: v })} />
        </Row>
        <Row label="Process priority" help="Higher priority gives Roblox more CPU time when other apps are busy.">
          <select className="input" value={s.priority} onChange={(e) => update({ priority: e.target.value as Settings["priority"] })}>
            <option value="below_normal">Below normal</option>
            <option value="normal">Normal</option>
            <option value="above_normal">Above normal</option>
            <option value="high">High</option>
          </select>
        </Row>
      </div>

      <h2>Clients</h2>
      <div className="panel rows">
        <Row label="Auto-arrange windows" help="After clients join, lay their windows out automatically. There's a short pause between each window so Roblox keeps up.">
          <select className="input" value={s.auto_arrange} onChange={(e) => update({ auto_arrange: e.target.value as Settings["auto_arrange"] })}>
            <option value="off">Off</option>
            <option value="tile">Tile</option>
            <option value="focus">Main focus</option>
          </select>
        </Row>
        <Row label="Throttle alts live" help="Caps how much CPU each alt may use, through Windows. A client is only capped once it's in a server and has run for a minute, so launches load at full speed. Also a quick toggle on the Running page and the island. The main is never throttled.">
          <Toggle on={s.alt_throttle} onChange={(v) => update({ alt_throttle: v })} />
        </Row>
        {s.alt_throttle && (
          <Row label="CPU per alt" help="Percent of your whole CPU each alt may use. Lower is lighter; too low can make an alt lag out.">
            <select className="input" value={s.alt_throttle_pct} onChange={(e) => update({ alt_throttle_pct: Number(e.target.value) })}>
              {[1, 2, 3, 5, 8, 10, 15].map((n) => <option key={n} value={n}>{n}%</option>)}
            </select>
          </Row>
        )}
        <Row label="Kick sound" help="Plays a Windows alert sound when an alt is kicked or disconnected. Not when you close a client yourself.">
          <Toggle on={s.kick_sound} onChange={(v) => update({ kick_sound: v })} />
        </Row>
        <Row label="Island" help="A small black pill at the top centre of your screen. Move your mouse to the top middle to open it; scroll to switch between stats and controls. It also drops down briefly on kicks and finished launches.">
          <Toggle on={s.island} onChange={(v) => update({ island: v })} />
        </Row>
      </div>

      <h2>Discord alerts</h2>
      <div className="panel rows">
        <Row label="Webhook URL" help="Umbra posts kicks, disconnects and crashes to this Discord channel webhook, as Umbra. Make one under Channel settings, Integrations, Webhooks.">
          <input className="input" style={{ width: 280 }} placeholder="https://discord.com/api/webhooks/…" defaultValue={s.webhook_url}
            onBlur={(e) => update({ webhook_url: e.target.value.trim() })} />
        </Row>
        <Row label="Your Discord user ID" help="Problems mention you so you get pinged. Turn on Developer Mode in Discord, then right-click your name and Copy User ID.">
          <input className="input" style={{ width: 200 }} placeholder="123456789012345678" defaultValue={s.discord_user_id}
            onBlur={(e) => update({ discord_user_id: e.target.value.replace(/\D/g, "") })} />
        </Row>
        <Row label="Also post launches" help="A quiet message when a launch finishes. No mention.">
          <Toggle on={s.notify_launch} onChange={(v) => update({ notify_launch: v })} />
        </Row>
        <Row label="Also post rejoins" help="A quiet message when Umbra rejoins a client. No mention.">
          <Toggle on={s.notify_rejoin} onChange={(v) => update({ notify_rejoin: v })} />
        </Row>
        <Row label="Test" help="Sends a test message with a mention.">
          <button className="btn sm ghost" disabled={!s.webhook_url}
            onClick={() => api.webhookTest().then(() => toast("Test sent", "good"), (e) => toast(`Couldn't send: ${e}`, "bad"))}>
            Send test
          </button>
        </Row>
      </div>

      <h2>Discord status</h2>
      <div className="panel rows">
        <Row label="Show what you're playing" help="Your Discord profile shows the game, its icon and how long you've played. Discord has to be open.">
          <Toggle on={s.discord_rpc} onChange={(v) => update({ discord_rpc: v })} />
        </Row>
        {s.discord_rpc && (
          <>
            <Row label="Discord application ID" help="Discord needs an app to show status under. Create a free one named Umbra in the Discord Developer Portal and paste its Application ID here.">
              <div className="flex" style={{ gap: 6 }}>
                <button className="btn sm ghost" onClick={() => openUrl("https://discord.com/developers/applications")}>Open portal</button>
                <input className="input" style={{ width: 200 }} placeholder="123456789012345678" defaultValue={s.discord_app_id}
                  onBlur={(e) => update({ discord_app_id: e.target.value.replace(/\D/g, "") })} />
              </div>
            </Row>
            <Row label="Join button" help="Adds a Join server button to your status so friends can join your main account's server.">
              <Toggle on={s.discord_join_button} onChange={(v) => update({ discord_join_button: v })} />
            </Row>
          </>
        )}
      </div>

      <div className="flex" style={{ justifyContent: "space-between", marginTop: 28, marginBottom: 12 }}>
        <h2 style={{ margin: 0 }}>Roblox performance</h2>
        <div className="seg">
          {Object.keys(PRESETS).map((p) => (
            <button key={p} onClick={() => { update(PRESETS[p]); toast(`${p} preset applied`, "good"); }}>{p}</button>
          ))}
        </div>
      </div>
      <div className="panel rows">
        <Row label="Frame rate cap" help="Roblox's own Maximum Frame Rate setting. Applied the next time Roblox starts with no other clients open.">
          <select className="input" value={s.fps_cap ?? ""} onChange={(e) => update({ fps_cap: num(e.target.value) })}>
            <option value="">Leave as is</option>
            {[30, 60, 75, 120, 144, 165, 240].map((f) => <option key={f} value={f}>{f} FPS</option>)}
          </select>
        </Row>
        <Row label="Graphics API" help="Direct3D 11 is the most stable on most PCs. Vulkan can be faster on some GPUs.">
          <select className="input" value={s.renderer} onChange={(e) => update({ renderer: e.target.value as Settings["renderer"] })}>
            <option value="auto">Automatic</option>
            <option value="d3d11">Direct3D 11</option>
            <option value="vulkan">Vulkan</option>
            <option value="opengl">OpenGL</option>
          </select>
        </Row>
        <Row label="Graphics quality override" help="Forces a render quality level, 1 is lowest. Leave as is to use the in-game slider.">
          <select className="input" value={s.quality_level ?? ""} onChange={(e) => update({ quality_level: num(e.target.value) })}>
            <option value="">Leave as is</option>
            {[1, 3, 5, 8, 10, 13, 16, 21].map((l) => <option key={l} value={l}>Level {l}</option>)}
          </select>
        </Row>
        <Row label="Anti-aliasing" help="MSAA samples. Off saves the most GPU.">
          <select className="input" value={s.msaa ?? ""} onChange={(e) => update({ msaa: num(e.target.value) })}>
            <option value="">Leave as is</option>
            <option value={0}>Off</option>
            <option value={1}>1×</option>
            <option value={2}>2×</option>
            <option value={4}>4×</option>
            <option value={8}>8×</option>
          </select>
        </Row>
        <Row label="Texture quality" help="Lower texture quality saves video memory, which helps when running many clients.">
          <select className="input" value={s.texture_quality ?? ""} onChange={(e) => update({ texture_quality: num(e.target.value) })}>
            <option value="">Leave as is</option>
            <option value={0}>Lowest</option>
            <option value={1}>Low</option>
            <option value={2}>Medium</option>
            <option value={3}>High</option>
          </select>
        </Row>
        <Row label="Hide grass" help="Removes terrain grass.">
          <Toggle on={s.disable_grass} onChange={(v) => update({ disable_grass: v })} />
        </Row>
        <Row label="Low detail geometry" help="Always uses the simplest version of unions and meshes.">
          <Toggle on={s.low_detail_geometry} onChange={(v) => update({ low_detail_geometry: v })} />
        </Row>
        <Row label="Freeze lighting updates" help="Stops voxel lighting from recalculating. Big CPU saving, but lighting can look wrong.">
          <Toggle on={s.pause_voxelizer} onChange={(v) => update({ pause_voxelizer: v })} />
        </Row>
        <Row label="Plain gray sky" help="Replaces the skybox with flat gray.">
          <Toggle on={s.gray_sky} onChange={(v) => update({ gray_sky: v })} />
        </Row>
        <Row label="Exclusive fullscreen" help="Alt+Enter switches to true fullscreen, which can lower input lag.">
          <Toggle on={s.exclusive_fullscreen} onChange={(v) => update({ exclusive_fullscreen: v })} />
        </Row>
        <Row label="Ignore display scaling" help="Renders at native resolution on high-DPI screens.">
          <Toggle on={s.disable_dpi_scale} onChange={(v) => update({ disable_dpi_scale: v })} />
        </Row>
      </div>
      <p className="muted mt" style={{ fontSize: 12 }}>
        Umbra only writes flags on Roblox's official allowlist and Roblox's own frame rate setting. It never changes the Roblox client.
      </p>
    </div>
  );
}

function Row({ label, help, children }: { label: string; help: string; children: ReactNode }) {
  return (
    <div className="setting">
      <div className="grow">
        <div className="label">{label}</div>
        <div className="help">{help}</div>
      </div>
      {children}
    </div>
  );
}
