//! Local persistence. Everything lives in one JSON file in the app's data
//! folder. Account cookies are stored only in encrypted form (see `secret`).

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Account {
    pub user_id: u64,
    pub username: String,
    pub display_name: String,
    #[serde(default)]
    pub alias: Option<String>,
    /// Encrypted `.ROBLOSECURITY` cookie, base64 of the DPAPI blob.
    pub cookie: String,
    pub added_at: u64,
    #[serde(default)]
    pub last_used: Option<u64>,
    #[serde(default = "yes")]
    pub valid: bool,
    /// Sign-ins for the other alt sets (one per VPN), by set id. Set 0, the
    /// default, keeps using `cookie` and `valid` above.
    #[serde(default)]
    pub sessions: HashMap<u32, Session>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Session {
    /// Encrypted cookie, like `Account::cookie`.
    pub cookie: String,
    pub valid: bool,
}

/// A named group of sign-ins, for example one per VPN location, so each
/// account keeps a separate session for each network it's used from.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct AltSet {
    pub id: u32,
    pub name: String,
}

impl Account {
    pub fn cookie_in(&self, set: u32) -> Option<&str> {
        if set == 0 {
            Some(self.cookie.as_str()).filter(|c| !c.is_empty())
        } else {
            self.sessions.get(&set).map(|s| s.cookie.as_str())
        }
    }
    pub fn valid_in(&self, set: u32) -> bool {
        if set == 0 {
            self.valid && !self.cookie.is_empty()
        } else {
            self.sessions.get(&set).is_some_and(|s| s.valid)
        }
    }
    pub fn set_cookie(&mut self, set: u32, enc: String) {
        if set == 0 {
            self.cookie = enc;
            self.valid = true;
        } else {
            self.sessions.insert(set, Session { cookie: enc, valid: true });
        }
    }
    pub fn set_valid(&mut self, set: u32, valid: bool) {
        if set == 0 {
            self.valid = valid;
        } else if let Some(s) = self.sessions.get_mut(&set) {
            s.valid = valid;
        }
    }
}

fn yes() -> bool {
    true
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct GameRef {
    pub place_id: u64,
    #[serde(default)]
    pub universe_id: Option<u64>,
    pub name: String,
    #[serde(default)]
    pub icon: Option<String>,
    pub at: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Settings {
    // Launching
    pub multi_instance: bool,
    pub launch_delay_ms: u64,
    pub auto_rejoin: bool,
    /// When several accounts launch together, the main account joins first
    /// and the others join its server.
    pub follow_main: bool,
    /// Accounts other than main run lighter: lower priority, Windows
    /// efficiency mode, trimmed memory, and a low frame rate and quality.
    pub low_power_alts: bool,
    pub alt_fps: u32,
    /// Frame rate the main account launches with when low-power alts is on.
    pub main_fps: u32,
    /// Treat the main like every other account: low power for all.
    pub all_low: bool,
    /// Umbra itself uses as little as possible: no effects, slower checks,
    /// and the window is unloaded when hidden to the tray.
    pub eco_mode: bool,
    /// Arrange windows whenever a client gets into a server: "off" | "tile" | "focus".
    pub auto_arrange: String,
    /// Cap alts' CPU (live) to this percent of the machine when on.
    pub alt_throttle: bool,
    pub alt_throttle_pct: u32,
    /// Discord webhook alerts.
    pub webhook_url: String,
    pub discord_user_id: String,
    pub notify_launch: bool,
    pub notify_rejoin: bool,
    /// Play a sound when a client is kicked, disconnects or crashes.
    pub kick_sound: bool,
    /// The island at the top centre of the screen.
    pub island: bool,
    /// Alts start muted (per-client, through Windows' volume mixer).
    pub mute_alts: bool,
    /// Moves the group to a busier server when the main's server drops
    /// below this many players.
    pub auto_hop: bool,
    pub auto_hop_min_players: u32,

    // Reminders, tray and appearance
    pub idle_reminder: bool,
    pub idle_minutes: u32,
    /// Runs the anti-AFK cycle on every client on a timer.
    pub anti_afk_auto: bool,
    pub anti_afk_minutes: u32,
    pub close_to_tray: bool,
    /// Check GitHub Releases for a new version on startup.
    pub auto_update: bool,
    /// "mono" | "ice" | "violet" | "rose" | "mint" | "amber"
    pub accent: String,
    pub glass: bool,
    pub animations: bool,
    pub magnetic: bool,
    pub spotlight: bool,
    pub ambient: bool,
    pub dock_magnify: bool,

    // Discord
    pub discord_rpc: bool,
    pub discord_app_id: String,
    pub discord_join_button: bool,
    /// "below_normal" | "normal" | "above_normal" | "high"
    pub priority: String,

    // Roblox performance (only Roblox-allowlisted flags and Roblox's own settings file)
    pub fps_cap: Option<u32>,
    /// "auto" | "d3d11" | "vulkan" | "opengl"
    pub renderer: String,
    pub msaa: Option<u32>,
    pub texture_quality: Option<u32>,
    pub quality_level: Option<u32>,
    pub disable_grass: bool,
    pub gray_sky: bool,
    pub exclusive_fullscreen: bool,
    pub disable_dpi_scale: bool,
    pub low_detail_geometry: bool,
    pub pause_voxelizer: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            multi_instance: true,
            launch_delay_ms: 4000,
            auto_rejoin: false,
            follow_main: true,
            low_power_alts: false,
            alt_fps: 30,
            main_fps: 60,
            all_low: false,
            eco_mode: false,
            auto_arrange: "off".into(),
            alt_throttle: false,
            alt_throttle_pct: 3,
            webhook_url: String::new(),
            discord_user_id: String::new(),
            notify_launch: false,
            notify_rejoin: false,
            kick_sound: true,
            island: true,
            mute_alts: false,
            auto_hop: false,
            auto_hop_min_players: 6,
            idle_reminder: true,
            idle_minutes: 15,
            anti_afk_auto: false,
            anti_afk_minutes: 10,
            close_to_tray: false,
            auto_update: true,
            accent: "mono".into(),
            glass: true,
            animations: true,
            magnetic: true,
            spotlight: true,
            ambient: true,
            dock_magnify: true,
            discord_rpc: false,
            discord_app_id: String::new(),
            discord_join_button: false,
            priority: "normal".into(),
            fps_cap: None,
            renderer: "auto".into(),
            msaa: None,
            texture_quality: None,
            quality_level: None,
            disable_grass: false,
            gray_sky: false,
            exclusive_fullscreen: false,
            disable_dpi_scale: false,
            low_detail_geometry: false,
            pause_voxelizer: false,
        }
    }
}

#[derive(Serialize, Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct Data {
    pub accounts: Vec<Account>,
    pub main_account: Option<u64>,
    /// Roblox's own frame rate cap and quality from before low-power alts
    /// changed them, restored before the main account launches.
    pub basic_restore: Option<(Option<i64>, Option<i64>)>,
    /// Extra alt sets; set 0 ("Default") always exists and isn't listed.
    pub sets: Vec<AltSet>,
    pub active_set: u32,
    pub favorites: Vec<GameRef>,
    pub recents: Vec<GameRef>,
    pub settings: Settings,
}

pub struct Store {
    path: PathBuf,
    data: Mutex<Data>,
}

impl Store {
    pub fn load(dir: PathBuf) -> Self {
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("umbra.json");
        let data = fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice::<Data>(&b).ok())
            .unwrap_or_default();
        Self {
            path,
            data: Mutex::new(data),
        }
    }

    pub fn read<R>(&self, f: impl FnOnce(&Data) -> R) -> R {
        let d = self.data.lock().unwrap();
        f(&d)
    }

    /// Mutate and persist atomically (write temp file, then rename).
    pub fn write<R>(&self, f: impl FnOnce(&mut Data) -> R) -> anyhow::Result<R> {
        let mut d = self.data.lock().unwrap();
        let r = f(&mut d);
        let bytes = serde_json::to_vec_pretty(&*d)?;
        let tmp = self.path.with_extension("json.tmp");
        fs::write(&tmp, bytes)?;
        fs::rename(&tmp, &self.path)?;
        Ok(r)
    }
}

pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}
