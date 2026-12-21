mod discord;
mod rbxlogs;
mod winextra;
mod launch;
mod login;
mod rbxsettings;
mod roblox;
mod secret;
mod store;

use launch::Target;
use roblox::Api;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use store::{now, Account, GameRef, Settings, Store};
use sysinfo::System;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_notification::NotificationExt;

type Res<T> = std::result::Result<T, String>;

fn e<E: std::fmt::Display>(err: E) -> String {
    err.to_string()
}

#[derive(Serialize, Clone, Debug)]
pub struct Instance {
    pub pid: u32,
    pub user_id: u64,
    pub username: String,
    pub target: Target,
    pub place_name: Option<String>,
    pub place_icon: Option<String>,
    pub started_at: u64,
    pub auto_rejoin: bool,
    pub low_power: bool,
    /// Audio muted through Windows' per-app volume.
    pub muted: bool,
    /// Whether Roblox's presence says this account is in a server right now
    /// (None until the first check).
    pub in_server: Option<bool>,
    #[serde(skip)]
    pub out_since: Option<u64>,
    /// Live CPU use (% of the whole machine) and memory.
    pub cpu: f32,
    pub ram_mb: u64,
    /// Frame rate cap this client started with (0 = Roblox's own).
    pub fps_cap: u32,
    /// Why it dropped out of its server, once it has.
    pub kicked: Option<String>,
    /// Last time the user had this client focused and was giving input.
    pub last_active: u64,
    #[serde(skip)]
    pub idle_notified: bool,
}

pub struct AppState {
    /// Launch queues running right now, and a request to stop them.
    launches: AtomicUsize,
    cancel_launch: AtomicBool,
    /// Alerts waiting for the next batched send: (kind, title, detail).
    alerts: Mutex<Vec<(String, String, String)>>,
    store: Store,
    api: Api,
    instances: Mutex<Vec<Instance>>,
    claimed: Mutex<HashSet<u32>>,
    rejoins: Mutex<HashMap<u64, Vec<u64>>>,
    heads: Mutex<HashMap<u64, String>>,
    multi_warning: Mutex<bool>,
    /// Roblox's settings file is held read-only with frame rate values for
    /// the next launch; released once every client has closed.
    /// When it was last locked, if it is.
    basic_locked: Mutex<Option<u64>>,
    rpc: discord::Rpc,
    /// Server the main account is in, for the Discord join button.
    main_job: Mutex<Option<(u64, String)>>,
    /// Windows each Roblox client owns, remembered so its tray icon can be
    /// removed after the client exits.
    client_windows: Mutex<HashMap<u32, Vec<isize>>>,
    /// Latest Roblox presence of every account.
    presence: Mutex<HashMap<u64, roblox::Presence>>,
    /// What each client's own log says (joined, in server, left).
    logs: Mutex<rbxlogs::Logs>,
    /// Tracker id of each recent launch -> (account, when).
    launch_ids: Mutex<HashMap<u64, (u64, u64)>>,
    /// When to auto-arrange windows next (a client just got into a server).
    arrange_due: Mutex<Option<u64>>,
    /// Keep the island showing until this time (unix secs), for an event.
    island_until: Mutex<u64>,
}

type S<'a> = State<'a, Arc<AppState>>;

impl AppState {
    fn cookie(&self, user_id: u64) -> Res<String> {
        let enc = self
            .store
            .read(|d| {
                let a = d.accounts.iter().find(|a| a.user_id == user_id)?;
                Some(a.cookie_in(d.active_set).map(str::to_string).ok_or_else(|| {
                    format!("{} isn't signed in on this alt set yet", a.alias.clone().unwrap_or_else(|| a.username.clone()))
                }))
            })
            .ok_or("Account not found")??;
        secret::decrypt(&enc).map_err(e)
    }

    /// The account picked as main, or the first account if none was picked.
    fn main_id(&self) -> Option<u64> {
        self.store.read(|d| {
            d.main_account
                .filter(|m| d.accounts.iter().any(|a| a.user_id == *m))
                .or_else(|| d.accounts.first().map(|a| a.user_id))
        })
    }

    fn mark_valid(&self, user_id: u64, valid: bool) {
        let _ = self.store.write(|d| {
            if let Some(a) = d.accounts.iter_mut().find(|a| a.user_id == user_id) {
                a.set_valid(d.active_set, valid);
            }
        });
    }

    fn emit_instances(&self, app: &AppHandle) {
        let list = self.instances.lock().unwrap().clone();
        let _ = app.emit("instances", list);
    }
}

// ---- Accounts -------------------------------------------------------------

#[derive(Serialize)]
struct AccountView {
    user_id: u64,
    username: String,
    display_name: String,
    alias: Option<String>,
    added_at: u64,
    last_used: Option<u64>,
    valid: bool,
    /// Has a sign-in in the current alt set at all.
    signed_in: bool,
    is_main: bool,
    headshot: Option<String>,
}

#[tauri::command]
async fn accounts_list(state: S<'_>) -> Res<Vec<AccountView>> {
    let (accounts, set): (Vec<Account>, u32) = state.store.read(|d| (d.accounts.clone(), d.active_set));
    let main = state.main_id();
    let missing: Vec<u64> = {
        let heads = state.heads.lock().unwrap();
        accounts
            .iter()
            .map(|a| a.user_id)
            .filter(|id| !heads.contains_key(id))
            .collect()
    };
    if !missing.is_empty() {
        let got = state.api.headshots(&missing).await;
        state.heads.lock().unwrap().extend(got);
    }
    let heads = state.heads.lock().unwrap();
    Ok(accounts
        .into_iter()
        .map(|a| AccountView {
            valid: a.valid_in(set),
            signed_in: a.cookie_in(set).is_some(),
            headshot: heads.get(&a.user_id).cloned(),
            is_main: Some(a.user_id) == main,
            user_id: a.user_id,
            username: a.username,
            display_name: a.display_name,
            alias: a.alias,
            added_at: a.added_at,
            last_used: a.last_used,
        })
        .collect())
}

async fn save_cookie(state: &AppState, cookie: &str) -> Res<u64> {
    let cookie = cookie.trim().trim_start_matches(".ROBLOSECURITY=").trim();
    if cookie.is_empty() {
        return Err("That cookie is empty".into());
    }
    let user = state.api.authenticated_user(cookie).await.map_err(e)?;
    if user.id == 0 {
        return Err("Roblox didn't recognise that session".into());
    }
    let enc = secret::encrypt(cookie).map_err(e)?;
    state
        .store
        .write(|d| {
            let set = d.active_set;
            if let Some(a) = d.accounts.iter_mut().find(|a| a.user_id == user.id) {
                a.set_cookie(set, enc);
                a.username = user.name.clone();
                a.display_name = user.display_name.clone();
            } else {
                let mut a = Account {
                    user_id: user.id,
                    username: user.name.clone(),
                    display_name: user.display_name.clone(),
                    alias: None,
                    cookie: String::new(),
                    added_at: now(),
                    last_used: None,
                    valid: false,
                    sessions: HashMap::new(),
                };
                a.set_cookie(set, enc);
                d.accounts.push(a);
            }
        })
        .map_err(e)?;
    Ok(user.id)
}

#[tauri::command]
async fn account_sign_in(app: AppHandle, state: S<'_>) -> Res<u64> {
    let cookie = login::sign_in(app).await.map_err(e)?;
    save_cookie(&state, &cookie).await
}

#[tauri::command]
async fn account_add_cookie(state: S<'_>, cookie: String) -> Res<u64> {
    save_cookie(&state, &cookie).await
}

#[tauri::command]
fn account_remove(state: S<'_>, user_id: u64) -> Res<()> {
    state
        .store
        .write(|d| d.accounts.retain(|a| a.user_id != user_id))
        .map_err(e)
}

#[tauri::command]
fn account_set_alias(state: S<'_>, user_id: u64, alias: Option<String>) -> Res<()> {
    let alias = alias.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    state
        .store
        .write(|d| {
            if let Some(a) = d.accounts.iter_mut().find(|a| a.user_id == user_id) {
                a.alias = alias;
            }
        })
        .map_err(e)
}

#[tauri::command]
fn account_move(state: S<'_>, user_id: u64, to: usize) -> Res<()> {
    state
        .store
        .write(|d| {
            if let Some(i) = d.accounts.iter().position(|a| a.user_id == user_id) {
                let a = d.accounts.remove(i);
                let to = to.min(d.accounts.len());
                d.accounts.insert(to, a);
            }
        })
        .map_err(e)
}

/// Re-checks every account's session and refreshes names.
#[tauri::command]
async fn accounts_check(state: S<'_>) -> Res<()> {
    let ids: Vec<u64> = state.store.read(|d| d.accounts.iter().map(|a| a.user_id).collect());
    for id in ids {
        let Ok(cookie) = state.cookie(id) else {
            state.mark_valid(id, false);
            continue;
        };
        match state.api.authenticated_user(&cookie).await {
            Ok(u) if u.id == id => {
                let _ = state.store.write(|d| {
                    let set = d.active_set;
                    if let Some(a) = d.accounts.iter_mut().find(|a| a.user_id == id) {
                        a.set_valid(set, true);
                        a.username = u.name;
                        a.display_name = u.display_name;
                    }
                });
            }
            Ok(_) => state.mark_valid(id, false),
            Err(err) if err.to_string().contains("expired") => state.mark_valid(id, false),
            Err(_) => {} // network trouble: leave as is
        }
    }
    state.heads.lock().unwrap().clear();
    Ok(())
}

#[derive(Serialize)]
struct SetsView {
    active: u32,
    sets: Vec<store::AltSet>,
}

fn sets_view(d: &store::Data) -> SetsView {
    let mut sets = vec![store::AltSet { id: 0, name: "Default".into() }];
    sets.extend(d.sets.iter().cloned());
    SetsView { active: d.active_set, sets }
}

#[tauri::command]
fn sets_list(state: S<'_>) -> SetsView {
    state.store.read(sets_view)
}

/// Makes a new, empty alt set and switches to it. Sign in again on the new
/// network to fill it.
#[tauri::command]
fn set_create(app: AppHandle, state: S<'_>, name: String) -> Res<SetsView> {
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err("Give the set a name, like the VPN location".into());
    }
    let v = state
        .store
        .write(|d| {
            let id = d.sets.iter().map(|s| s.id).max().unwrap_or(0) + 1;
            d.sets.push(store::AltSet { id, name });
            d.active_set = id;
            sets_view(d)
        })
        .map_err(e)?;
    switched(&app, &state);
    Ok(v)
}

#[tauri::command]
fn set_switch(app: AppHandle, state: S<'_>, id: u32) -> Res<SetsView> {
    let v = state
        .store
        .write(|d| {
            if id == 0 || d.sets.iter().any(|s| s.id == id) {
                d.active_set = id;
            }
            sets_view(d)
        })
        .map_err(e)?;
    switched(&app, &state);
    Ok(v)
}

#[tauri::command]
fn set_rename(state: S<'_>, id: u32, name: String) -> Res<SetsView> {
    let name = name.trim().to_string();
    state
        .store
        .write(|d| {
            if let Some(s) = d.sets.iter_mut().find(|s| s.id == id).filter(|_| !name.is_empty()) {
                s.name = name;
            }
            sets_view(d)
        })
        .map_err(e)
}

/// Deletes an alt set and the sign-ins saved in it. The default set stays.
#[tauri::command]
fn set_delete(app: AppHandle, state: S<'_>, id: u32) -> Res<SetsView> {
    if id == 0 {
        return Err("The default set can't be deleted".into());
    }
    let v = state
        .store
        .write(|d| {
            d.sets.retain(|s| s.id != id);
            for a in &mut d.accounts {
                a.sessions.remove(&id);
            }
            if d.active_set == id {
                d.active_set = 0;
            }
            sets_view(d)
        })
        .map_err(e)?;
    switched(&app, &state);
    Ok(v)
}

/// After the active set changes: drop cached lookups made with the old
/// sessions and tell every window.
fn switched(app: &AppHandle, state: &AppState) {
    state.presence.lock().unwrap().clear();
    let name = state.store.read(|d| sets_view(d).sets.into_iter().find(|s| s.id == d.active_set).map(|s| s.name));
    let _ = app.emit("set-changed", name.clone());
    if let Some(n) = name {
        let _ = app.emit("island-event", format!("Alt set: {n}"));
    }
}

#[tauri::command]
fn account_set_main(state: S<'_>, user_id: u64) -> Res<()> {
    state.store.write(|d| d.main_account = Some(user_id)).map_err(e)
}

#[derive(Serialize)]
struct BefriendReport {
    made: usize,
    already: usize,
    failed: Vec<String>,
}

/// Makes every saved account friends with every other one.
#[tauri::command]
async fn accounts_befriend(state: S<'_>) -> Res<BefriendReport> {
    let accs: Vec<(u64, String)> = state.store.read(|d| {
        d.accounts
            .iter()
            .filter(|a| a.valid_in(d.active_set))
            .map(|a| (a.user_id, a.alias.clone().unwrap_or_else(|| a.username.clone())))
            .collect()
    });
    if accs.len() < 2 {
        return Err("You need at least two signed-in accounts".into());
    }
    let mut cookies = HashMap::new();
    for (id, _) in &accs {
        cookies.insert(*id, state.cookie(*id)?);
    }
    let name = |id: u64| accs.iter().find(|a| a.0 == id).map(|a| a.1.clone()).unwrap_or_default();
    let mut rep = BefriendReport { made: 0, already: 0, failed: vec![] };
    for i in 0..accs.len() {
        let a = accs[i].0;
        let others: Vec<u64> = accs[i + 1..].iter().map(|x| x.0).collect();
        if others.is_empty() {
            continue;
        }
        let statuses = state
            .api
            .friend_statuses(a, &others, &cookies[&a])
            .await
            .unwrap_or_default();
        for b in others {
            let st = statuses.get(&b).map(|s| s.as_str()).unwrap_or("NotFriends");
            let r = match st {
                "Friends" => {
                    rep.already += 1;
                    continue;
                }
                // a already asked b: b accepts.
                "RequestSent" => state.api.accept_friend_request(a, &cookies[&b]).await,
                // b already asked a: a accepts.
                "RequestReceived" => state.api.accept_friend_request(b, &cookies[&a]).await,
                _ => match state.api.send_friend_request(b, &cookies[&a]).await {
                    Ok(()) => {
                        tokio::time::sleep(Duration::from_millis(600)).await;
                        state.api.accept_friend_request(a, &cookies[&b]).await
                    }
                    Err(err) => Err(err),
                },
            };
            match r {
                Ok(()) => rep.made += 1,
                Err(err) => rep.failed.push(format!("{} + {}: {err}", name(a), name(b))),
            }
            tokio::time::sleep(Duration::from_millis(400)).await;
        }
    }
    Ok(rep)
}

#[derive(Serialize)]
struct HomeFeed {
    /// Rows that belong to the main account (e.g. recently played).
    personal: Vec<roblox::Sort>,
    popular: Vec<roblox::Sort>,
}

fn is_personal(id: &str) -> bool {
    let id = id.to_lowercase();
    ["continue", "recent", "played", "favorite", "friend-activity", "friends-"]
        .iter()
        .any(|k| id.contains(k))
}

#[tauri::command]
async fn home_feed(state: S<'_>) -> Res<HomeFeed> {
    let cookie = state.main_id().and_then(|id| state.cookie(id).ok());
    let sorts = match &cookie {
        Some(c) => match state.api.sorts(Some(c)).await {
            Ok(s) => s,
            Err(_) => state.api.sorts(None).await.map_err(e)?,
        },
        None => state.api.sorts(None).await.map_err(e)?,
    };
    let (personal, popular) = sorts.into_iter().partition(|s| is_personal(&s.id));
    Ok(HomeFeed { personal, popular })
}

#[tauri::command]
async fn private_servers(state: S<'_>, place_id: u64) -> Res<Vec<roblox::PrivateServer>> {
    let Some(main) = state.main_id() else { return Ok(vec![]) };
    let cookie = state.cookie(main)?;
    state.api.private_servers(place_id, &cookie).await.map_err(e)
}

#[tauri::command]
async fn friends_online(state: S<'_>, user_id: u64) -> Res<Vec<roblox::Friend>> {
    let cookie = state.cookie(user_id)?;
    state.api.friends_online(user_id, &cookie).await.map_err(e)
}

// ---- Avatar ---------------------------------------------------------------

#[tauri::command]
async fn outfits_list(state: S<'_>, user_id: u64) -> Res<Vec<roblox::Outfit>> {
    let cookie = state.cookie(user_id)?;
    state.api.outfits(user_id, &cookie).await.map_err(e)
}

#[tauri::command]
async fn outfit_wear(state: S<'_>, user_id: u64, outfit_id: u64) -> Res<()> {
    let cookie = state.cookie(user_id)?;
    state.api.wear_outfit(outfit_id, &cookie).await.map_err(e)
}

#[tauri::command]
async fn avatar_render(state: S<'_>, user_id: u64) -> Res<Option<String>> {
    Ok(state.api.avatar_render(user_id).await)
}

// ---- Games ----------------------------------------------------------------

#[tauri::command]
async fn games_search(state: S<'_>, query: String) -> Res<Vec<roblox::GameCard>> {
    let q = query.trim();
    if q.is_empty() {
        return Ok(vec![]);
    }
    // A bare place ID or game link jumps straight to that game.
    if let Some(pid) = parse_place_id(q) {
        if let Ok(g) = state.api.game_detail(pid).await {
            return Ok(vec![roblox::GameCard {
                universe_id: g.universe_id,
                place_id: g.place_id,
                name: g.name,
                creator: g.creator,
                playing: g.playing,
                likes: 0,
                dislikes: 0,
                icon: g.icon,
            }]);
        }
    }
    state.api.search_games(q).await.map_err(e)
}

#[tauri::command]
async fn game_detail(state: S<'_>, place_id: u64) -> Res<roblox::GameDetail> {
    state.api.game_detail(place_id).await.map_err(e)
}

#[tauri::command]
async fn game_servers(state: S<'_>, place_id: u64, cursor: Option<String>) -> Res<roblox::ServerPage> {
    state.api.servers(place_id, cursor).await.map_err(e)
}

#[tauri::command]
async fn game_icons(state: S<'_>, universe_ids: Vec<u64>) -> Res<HashMap<u64, String>> {
    Ok(state.api.game_icons(&universe_ids).await)
}

#[derive(Serialize)]
struct Library {
    favorites: Vec<GameRef>,
    recents: Vec<GameRef>,
}

#[tauri::command]
fn library(state: S<'_>) -> Library {
    state.store.read(|d| Library {
        favorites: d.favorites.clone(),
        recents: d.recents.clone(),
    })
}

#[tauri::command]
fn favorite_set(state: S<'_>, game: GameRef, on: bool) -> Res<()> {
    state
        .store
        .write(|d| {
            d.favorites.retain(|g| g.place_id != game.place_id);
            if on {
                d.favorites.insert(0, GameRef { at: now(), ..game });
            }
        })
        .map_err(e)
}

#[tauri::command]
fn recent_remove(state: S<'_>, place_id: u64) -> Res<()> {
    state
        .store
        .write(|d| d.recents.retain(|g| g.place_id != place_id))
        .map_err(e)
}

fn parse_place_id(s: &str) -> Option<u64> {
    if let Ok(n) = s.parse::<u64>() {
        return Some(n);
    }
    let re = regex::Regex::new(r"roblox\.com/(?:[a-z]{2}/)?games/(\d+)").ok()?;
    re.captures(s).and_then(|c| c[1].parse().ok())
}

/// Turns anything a user might paste (place ID, game link, private server
/// link, server join link, profile link) into a launch target.
#[tauri::command]
async fn resolve_link(state: S<'_>, input: String) -> Res<Target> {
    let s = input.trim();
    let grab = |pat: &str| -> Option<String> {
        regex::Regex::new(pat)
            .ok()?
            .captures(s)
            .map(|c| c[1].to_string())
    };

    if let Some(code) = grab(r"privateServerLinkCode=([A-Za-z0-9_-]+)") {
        if let Some(pid) = parse_place_id(s) {
            return Ok(Target::Private { place_id: pid, link_code: code });
        }
    }
    if let (Some(pid), Some(job)) = (
        grab(r"[?&]placeId=(\d+)"),
        grab(r"[?&]gameInstanceId=([0-9a-fA-F-]{36})"),
    ) {
        return Ok(Target::Server { place_id: pid.parse().map_err(e)?, job_id: job });
    }
    if let Some(code) = grab(r"share\?code=([A-Za-z0-9]+)") {
        if s.contains("type=Server") {
            let (v, _) = state
                .api
                .send(
                    reqwest::Method::POST,
                    "https://apis.roblox.com/sharelinks/v1/resolve-link",
                    // Any saved account can resolve a share link.
                    &first_cookie(&state)?,
                    Some(serde_json::json!({ "linkId": code, "linkType": "Server" })),
                )
                .await
                .map_err(e)?;
            let d = &v["privateServerInviteData"];
            let pid = d["placeId"].as_u64().ok_or("That share link has expired")?;
            let lc = d["linkCode"]
                .as_str()
                .or_else(|| d["privateServerLinkCode"].as_str())
                .ok_or("That share link has expired")?;
            return Ok(Target::Private { place_id: pid, link_code: lc.to_string() });
        }
    }
    if let Some(uid) = grab(r"roblox\.com/(?:[a-z]{2}/)?users/(\d+)") {
        return Ok(Target::Follow { user_id: uid.parse().map_err(e)? });
    }
    if let Some(pid) = parse_place_id(s) {
        return Ok(Target::Game { place_id: pid });
    }
    Err("Paste a game link, place ID, private server link or profile link".into())
}

fn first_cookie(state: &AppState) -> Res<String> {
    let id = state
        .store
        .read(|d| d.accounts.iter().find(|a| a.valid_in(d.active_set)).map(|a| a.user_id))
        .ok_or("Add an account first")?;
    state.cookie(id)
}

// ---- Launching ------------------------------------------------------------

#[derive(Serialize)]
struct LaunchResult {
    user_id: u64,
    ok: bool,
    error: Option<String>,
}

#[derive(Serialize)]
struct LaunchReport {
    results: Vec<LaunchResult>,
    warning: Option<String>,
}

fn prepare_roblox(state: &AppState) -> Option<String> {
    let settings = state.store.read(|d| d.settings.clone());
    let mut warning = None;
    if settings.multi_instance && !launch::multi_instance_active() {
        match launch::enable_multi_instance() {
            Ok(launch::Lock::Owned) => {}
            Ok(launch::Lock::HeldElsewhere) => {
                let mut sys = System::new();
                if !launch::roblox_pids(&mut sys).is_empty() {
                    // A client opened before Umbra owns the lock, so new
                    // clients would replace it instead of running alongside.
                    warning = Some(
                        "A Roblox window that was open before Umbra is blocking multi-instance. Close all Roblox windows once, then launch again.".to_string(),
                    );
                }
                // Otherwise another app (e.g. a bootstrapper with its own
                // multi-instance option) holds the lock, which works too.
            }
            Err(err) => warning = Some(err.to_string()),
        }
    }
    let _ = rbxsettings::apply_flags(&settings);
    *state.multi_warning.lock().unwrap() = warning.is_some();
    warning
}

async fn launch_one(app: &AppHandle, state: &Arc<AppState>, user_id: u64, target: &Target, auto_rejoin: bool) -> Res<()> {
    let cookie = state.cookie(user_id)?;
    let ticket = match state.api.auth_ticket(&cookie).await {
        Ok(t) => t,
        Err(err) => {
            if err.to_string().contains("expired") {
                state.mark_valid(user_id, false);
            }
            return Err(err.to_string());
        }
    };
    let (low_power, alt_fps, fps_cap) = {
        let main = state.main_id();
        state.store.read(|d| {
            (
                d.settings.low_power_alts
                    && (d.settings.all_low || (main.is_some() && main != Some(user_id))),
                d.settings.alt_fps,
                d.settings.fps_cap,
            )
        })
    };
    apply_basic_for(state, low_power, alt_fps, fps_cap);

    let mut sys = System::new();
    let before = launch::roblox_pids(&mut sys);
    let btid = launch::new_tracker_id();
    {
        let mut ids = state.launch_ids.lock().unwrap();
        let t = now();
        ids.retain(|_, (_, at)| t.saturating_sub(*at) < 24 * 3600);
        ids.insert(btid, (user_id, t));
    }
    launch::spawn(&launch::launch_uri(&ticket, target, btid)).map_err(e)?;

    let username = state
        .store
        .write(|d| {
            d.accounts.iter_mut().find(|a| a.user_id == user_id).map(|a| {
                a.last_used = Some(now());
                a.alias.clone().unwrap_or_else(|| a.username.clone())
            })
        })
        .map_err(e)?
        .unwrap_or_default();

    let app = app.clone();
    let state = state.clone();
    let target = target.clone();
    tauri::async_runtime::spawn(async move {
        track_new_client(app, state, before, btid, user_id, username, target, auto_rejoin, low_power).await;
    });
    Ok(())
}

/// Waits for the client we just started to appear and records it.
#[allow(clippy::too_many_arguments)]
async fn track_new_client(
    app: AppHandle,
    state: Arc<AppState>,
    before: HashSet<u32>,
    btid: u64,
    user_id: u64,
    username: String,
    target: Target,
    auto_rejoin: bool,
    low_power: bool,
) {
    let mut sys = System::new();
    // Up to 3 minutes: a bootstrapper may update Roblox before starting it.
    for _ in 0..360 {
        tokio::time::sleep(Duration::from_millis(500)).await;
        let now_pids = launch::roblox_pids(&mut sys);
        let pid = {
            // The client whose command line carries this launch's tracker id
            // is ours for sure; otherwise the oldest new client that no
            // other launch can claim by its own tracker id.
            let others: Vec<String> = state
                .launch_ids
                .lock()
                .unwrap()
                .keys()
                .filter(|k| **k != btid)
                .map(|k| k.to_string())
                .collect();
            let mine = btid.to_string();
            let mut claimed = state.claimed.lock().unwrap();
            let mut exact = None;
            let mut fresh: Vec<(u64, u32)> = Vec::new();
            for p in now_pids.iter().filter(|p| !before.contains(p) && !claimed.contains(p)) {
                let cmd = launch::cmdline(&mut sys, *p);
                if cmd.contains(&mine) {
                    exact = Some(*p);
                    break;
                }
                if others.iter().any(|o| cmd.contains(o.as_str())) {
                    continue;
                }
                let st = sys
                    .process(sysinfo::Pid::from_u32(*p))
                    .map(|pr| pr.start_time())
                    .unwrap_or(u64::MAX);
                fresh.push((st, *p));
            }
            fresh.sort();
            let pid = exact.or_else(|| fresh.first().map(|(_, p)| *p));
            if let Some(p) = pid {
                claimed.insert(p);
            }
            pid
        };
        let Some(pid) = pid else { continue };

        if low_power {
            launch::set_priority(pid, "below_normal");
            launch::efficiency_mode(pid);
        } else {
            let priority = state.store.read(|d| d.settings.priority.clone());
            launch::set_priority(pid, &priority);
        }

        let (place_name, place_icon) = match target.place_id() {
            Some(pid) => match state.api.game_detail(pid).await {
                Ok(g) => {
                    let gr = GameRef {
                        place_id: g.place_id,
                        universe_id: Some(g.universe_id),
                        name: g.name.clone(),
                        icon: g.icon.clone(),
                        at: now(),
                    };
                    let _ = state.store.write(|d| {
                        d.recents.retain(|r| r.place_id != gr.place_id);
                        d.recents.insert(0, gr);
                        d.recents.truncate(24);
                    });
                    (Some(g.name), g.icon)
                }
                Err(_) => (None, None),
            },
            None => (None, None),
        };

        let main = state.main_id();
        let muted = main.is_some() && main != Some(user_id) && state.store.read(|d| d.settings.mute_alts);
        state.instances.lock().unwrap().push(Instance {
            pid,
            user_id,
            username,
            target,
            place_name,
            place_icon,
            started_at: store::now(),
            auto_rejoin,
            low_power,
            muted,
            in_server: None,
            out_since: None,
            cpu: 0.0,
            ram_mb: 0,
            fps_cap: fps_cap_for(&state, low_power),
            kicked: None,
            last_active: store::now(),
            idle_notified: false,
        });
        state.emit_instances(&app);
        let _ = app.emit("library-changed", ());
        return;
    }
}

/// Roblox reads its frame rate cap and quality level from one shared file
/// when a client starts. Alts get low values; the main account gets the
/// user's own values back.
/// Puts the right frame rate and quality in Roblox's settings file for the
/// next client to read. With low-power alts on, the file is then made
/// read-only so no running client can save over it.
fn apply_basic_for(state: &AppState, low_power: bool, alt_fps: u32, fps_cap: Option<u32>) {
    let (lp_on, main_fps) = state.store.read(|d| (d.settings.low_power_alts, d.settings.main_fps));
    rbxsettings::set_readonly(false);
    // The user's own quality, saved before alts ever changed it.
    if state.store.read(|d| d.basic_restore).is_none() {
        let current = rbxsettings::read_basic();
        let _ = state.store.write(|d| d.basic_restore = Some(current));
    }
    let (_, quality) = state.store.read(|d| d.basic_restore).unwrap_or((None, None));
    if low_power {
        let _ = rbxsettings::write_basic(Some(alt_fps.clamp(5, 240) as i64), Some(1));
    } else {
        let fps = if lp_on { Some(main_fps.clamp(5, 240)) } else { fps_cap.map(|c| c.clamp(30, 240)) };
        let _ = rbxsettings::write_basic(fps.map(|f| f as i64), quality.filter(|q| *q > 1));
    }
    if lp_on {
        rbxsettings::set_readonly(true);
        *state.basic_locked.lock().unwrap() = Some(now());
    }
}

/// Once no Roblox client is open, gives Roblox its settings file back with
/// the main account's values, so a normal Roblox launch isn't stuck at the
/// alt frame rate.
fn release_basic(state: &AppState) {
    let mut locked = state.basic_locked.lock().unwrap();
    // Leave it during a launch: the client may not have started yet.
    match *locked {
        Some(at) if now().saturating_sub(at) > 180 => {}
        _ => return,
    }
    *locked = None;
    let main_fps = state.store.read(|d| d.settings.main_fps);
    let (_, quality) = state.store.read(|d| d.basic_restore).unwrap_or((None, None));
    rbxsettings::set_readonly(false);
    let _ = rbxsettings::write_basic(Some(main_fps.clamp(5, 240) as i64), quality.filter(|q| *q > 1));
}

fn update_presence(state: &AppState) {
    let s = state.store.read(|d| d.settings.clone());
    if !s.discord_rpc || s.discord_app_id.trim().is_empty() {
        state.rpc.set(None);
        return;
    }
    let list = state.instances.lock().unwrap().clone();
    let main = state.main_id();
    let Some(inst) = list
        .iter()
        .find(|i| Some(i.user_id) == main)
        .or_else(|| list.first())
    else {
        state.rpc.set(None);
        return;
    };
    let place_id = inst.target.place_id();
    let job_id = match &inst.target {
        Target::Server { job_id, .. } => Some(job_id.clone()),
        _ if Some(inst.user_id) == main => state
            .main_job
            .lock()
            .unwrap()
            .as_ref()
            .filter(|(p, _)| Some(*p) == place_id)
            .map(|(_, j)| j.clone()),
        _ => None,
    };
    let state_line = if list.len() > 1 {
        format!("{} accounts playing", list.len())
    } else {
        "Playing with Umbra".to_string()
    };
    state.rpc.set(Some(discord::Presence {
        app_id: s.discord_app_id.trim().to_string(),
        game: inst.place_name.clone().unwrap_or_else(|| "Roblox".into()),
        state: state_line,
        icon: inst.place_icon.clone(),
        place_id,
        job_id,
        started_ms: inst.started_at as i64 * 1000,
        join_button: s.discord_join_button,
    }));
}

#[tauri::command]
async fn launch(app: AppHandle, state: S<'_>, user_ids: Vec<u64>, target: Target) -> Res<LaunchReport> {
    let state: Arc<AppState> = state.inner().clone();
    run_launch(&app, &state, user_ids, target).await
}

async fn run_launch(app: &AppHandle, state: &Arc<AppState>, user_ids: Vec<u64>, target: Target) -> Res<LaunchReport> {
    if state.launches.fetch_add(1, Ordering::SeqCst) == 0 {
        state.cancel_launch.store(false, Ordering::SeqCst);
    }
    let _ = app.emit("launching", true);
    let r = run_launch_inner(app, state, user_ids, target).await;
    if state.launches.fetch_sub(1, Ordering::SeqCst) == 1 {
        state.cancel_launch.store(false, Ordering::SeqCst);
        let _ = app.emit("launching", false);
    }
    r
}

fn cancelled(state: &AppState) -> bool {
    state.cancel_launch.load(Ordering::SeqCst)
}

/// Sleeps, waking early (returning false) if the launch is cancelled.
async fn wait_or_cancel(state: &AppState, d: Duration) -> bool {
    let end = std::time::Instant::now() + d;
    while std::time::Instant::now() < end {
        if cancelled(state) {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(200).min(end - std::time::Instant::now())).await;
    }
    !cancelled(state)
}

/// Stops every launch queue before its next account. Clients that already
/// started keep running.
#[tauri::command]
fn launch_cancel(app: AppHandle, state: S<'_>) -> bool {
    if state.launches.load(Ordering::SeqCst) == 0 {
        return false;
    }
    state.cancel_launch.store(true, Ordering::SeqCst);
    let _ = app.emit("toast", "Cancelling launch…");
    true
}

async fn run_launch_inner(app: &AppHandle, state: &Arc<AppState>, user_ids: Vec<u64>, target: Target) -> Res<LaunchReport> {
    let app = app.clone();
    let state = state.clone();
    if user_ids.is_empty() {
        return Err("Pick at least one account".into());
    }
    let mut warning = prepare_roblox(&state);
    let (delay, auto_rejoin, together, lp_on, all_low) = state.store.read(|d| {
        (
            d.settings.launch_delay_ms,
            d.settings.auto_rejoin,
            d.settings.follow_main,
            d.settings.low_power_alts,
            d.settings.all_low,
        )
    });

    // Alts go first and the main account last, so the alt frame rate is set
    // once for all of them and the main gets its own right before it starts.
    let mut order = user_ids.clone();
    let main = state.main_id().filter(|m| order.contains(m));
    if let Some(m) = main {
        order.retain(|x| *x != m);
        order.push(m);
    }
    // "Join together": the first client's server becomes everyone's.
    let together = together && order.len() > 1 && !target.is_private() && !matches!(target, Target::Server { .. });
    // Main gets a different frame rate than the alts before it.
    let switch_for_main = lp_on && !all_low && main.is_some() && order.len() > 1;

    let total = order.len();
    let mut results = Vec::new();
    let mut next_target = target.clone();
    let mut stopped = false;
    for (i, id) in order.iter().enumerate() {
        let is_main = Some(*id) == main;
        if cancelled(&state) {
            stopped = true;
            break;
        }
        if i == 1 && together {
            let _ = app.emit("toast", "Waiting for the first client to load in…");
            match wait_for_server(&state, order[0], &target).await {
                Some(t) => next_target = t,
                None => {
                    let _ = app.emit("toast", "Couldn't see the first client's server, so the rest are joining the game normally");
                }
            }
        } else if i > 0
            && !(is_main && switch_for_main)
            && !wait_or_cancel(&state, Duration::from_millis(delay.clamp(1000, 60_000))).await
        {
            stopped = true;
            break;
        }
        if is_main && switch_for_main {
            // Let the last alt read the alt frame rate, switch to the main's,
            // and give the file a moment before the main starts.
            if !wait_or_cancel(&state, Duration::from_secs(5)).await {
                stopped = true;
                break;
            }
            let (alt_fps, fps_cap) = state.store.read(|d| (d.settings.alt_fps, d.settings.fps_cap));
            apply_basic_for(&state, false, alt_fps, fps_cap);
            if !wait_or_cancel(&state, Duration::from_secs(5)).await {
                stopped = true;
                break;
            }
        }
        if cancelled(&state) {
            stopped = true;
            break;
        }
        let t = if i == 0 { &target } else { &next_target };
        let r = launch_one(&app, &state, *id, t, auto_rejoin).await;
        let _ = app.emit("launch-progress", (i + 1, total));
        let failed_first = i == 0 && r.is_err() && together;
        results.push(LaunchResult {
            user_id: *id,
            ok: r.is_ok(),
            error: r.err(),
        });
        if warning.is_some() {
            break; // without multi-instance only one client can run
        }
        if failed_first {
            warning = Some("The first account couldn't launch, so the others weren't started.".into());
            break;
        }
    }
    let ok = results.iter().filter(|r| r.ok).count();
    if stopped {
        warning = Some(format!("Launch cancelled. {ok} of {total} started; those keep running."));
        let _ = app.emit("launch-progress", (total, total));
    }
    if ok > 0 && !stopped {
        let game = match target.place_id() {
            Some(p) => state.api.game_detail(p).await.map(|g| g.name).unwrap_or_default(),
            None => String::new(),
        };
        let _ = notify(&app, &state, "launch", &format!("Launched {ok} client{}", if ok == 1 { "" } else { "s" }), &game).await;
    }
    Ok(LaunchReport { results, warning })
}

/// Polls the main account's presence until it is in a server, then returns a
/// target that joins that exact server.
async fn wait_for_server(state: &AppState, main: u64, target: &Target) -> Option<Target> {
    let cookie = state.cookie(main).ok()?;
    if !wait_or_cancel(state, Duration::from_secs(6)).await {
        return None;
    }
    for _ in 0..40 {
        if cancelled(state) {
            return None;
        }
        if let Some((place, job)) = state.api.in_game(main, &cookie).await {
            let matches = match target.place_id() {
                Some(p) => p == place || target_universe_match(state, p, place).await,
                None => true,
            };
            if matches {
                return Some(Target::Server { place_id: place, job_id: job });
            }
        }
        tokio::time::sleep(Duration::from_secs(3)).await;
    }
    None
}

/// Games can teleport players from the start place into a sub-place.
async fn target_universe_match(state: &AppState, a: u64, b: u64) -> bool {
    match (state.api.universe_of_place(a).await, state.api.universe_of_place(b).await) {
        (Ok(x), Ok(y)) => x == y,
        _ => false,
    }
}

#[tauri::command]
fn instance_focus(pid: u32) -> bool {
    launch::focus(pid)
}

/// Moves a group of clients in the same game to a different public server
/// with room for all of them, main account first.
#[tauri::command]
async fn server_hop(app: AppHandle, state: S<'_>, pids: Vec<u32>) -> Res<LaunchReport> {
    let state: Arc<AppState> = state.inner().clone();
    hop_group(&app, &state, pids).await
}

async fn hop_group(app: &AppHandle, state: &Arc<AppState>, pids: Vec<u32>) -> Res<LaunchReport> {
    let group: Vec<Instance> = state
        .instances
        .lock()
        .unwrap()
        .iter()
        .filter(|i| pids.contains(&i.pid))
        .cloned()
        .collect();
    if group.is_empty() {
        return Err("Those clients aren't running anymore".into());
    }
    let place = group
        .iter()
        .find_map(|i| i.target.place_id())
        .ok_or("Can't hop: Umbra doesn't know which game these clients are in")?;
    if group.iter().any(|i| i.target.is_private()) {
        return Err("Server hop only works in public servers".into());
    }

    // Servers the group is in now, so we don't hop back into one.
    let mut current: HashSet<String> = group
        .iter()
        .filter_map(|i| match &i.target {
            Target::Server { job_id, .. } => Some(job_id.clone()),
            _ => None,
        })
        .collect();
    if let Some(m) = state.main_id().filter(|m| group.iter().any(|i| i.user_id == *m)) {
        if let Ok(c) = state.cookie(m) {
            if let Some((_, job)) = state.api.in_game(m, &c).await {
                current.insert(job);
            }
        }
    }

    let need = group.len() as u64;
    let mut pick = None;
    let mut cursor = None;
    for _ in 0..3 {
        let page = state.api.servers(place, cursor.clone()).await.map_err(e)?;
        let mut options: Vec<_> = page
            .servers
            .into_iter()
            .filter(|s| !current.contains(&s.id) && s.max_players.saturating_sub(s.playing) >= need)
            .collect();
        if !options.is_empty() {
            // Prefer busy servers, but vary the choice a little.
            options.truncate(20);
            let i = rand::random::<usize>() % options.len();
            pick = Some(options.swap_remove(i).id);
            break;
        }
        match page.next {
            Some(n) => cursor = Some(n),
            None => break,
        }
    }
    let job = pick.ok_or("No other server has room for your whole group right now")?;

    // Close the clients without triggering auto-rejoin, then relaunch.
    state.instances.lock().unwrap().retain(|i| !pids.contains(&i.pid));
    let gp: Vec<u32> = group.iter().map(|i| i.pid).collect();
    let _ = tauri::async_runtime::spawn_blocking(move || close_clients(&gp)).await;
    state.emit_instances(app);
    tokio::time::sleep(Duration::from_secs(1)).await;
    let users: Vec<u64> = group.iter().map(|i| i.user_id).collect();
    run_launch(app, state, users, Target::Server { place_id: place, job_id: job }).await
}

#[tauri::command]
fn instances_list(state: S<'_>) -> Vec<Instance> {
    state.instances.lock().unwrap().clone()
}

#[tauri::command]
fn instance_kill(app: AppHandle, state: S<'_>, pid: u32) -> bool {
    state.instances.lock().unwrap().retain(|i| i.pid != pid);
    std::thread::spawn(move || close_clients(&[pid]));
    state.emit_instances(&app);
    true
}

/// Closes clients the way clicking X does, so each removes its own tray
/// icon, and force-closes any still open after 4 seconds.
fn close_clients(pids: &[u32]) {
    for pid in pids {
        winextra::close_gracefully(*pid);
    }
    let mut sys = System::new();
    for _ in 0..20 {
        std::thread::sleep(Duration::from_millis(200));
        let alive = launch::roblox_pids(&mut sys);
        if !pids.iter().any(|p| alive.contains(p)) {
            return;
        }
    }
    let alive = launch::roblox_pids(&mut sys);
    for pid in pids.iter().filter(|p| alive.contains(p)) {
        launch::kill(*pid);
    }
}

fn close_all_clients(app: &AppHandle, state: &AppState) {
    let mut pids: Vec<u32> = state.instances.lock().unwrap().drain(..).map(|i| i.pid).collect();
    let mut sys = System::new();
    pids.extend(launch::roblox_pids(&mut sys));
    pids.sort();
    pids.dedup();
    std::thread::spawn(move || close_clients(&pids));
    state.emit_instances(app);
}

#[tauri::command]
fn instances_kill_all(app: AppHandle, state: S<'_>) {
    close_all_clients(&app, &state);
}

#[tauri::command]
fn instance_set_rejoin(app: AppHandle, state: S<'_>, pid: u32, on: bool) {
    if let Some(i) = state.instances.lock().unwrap().iter_mut().find(|i| i.pid == pid) {
        i.auto_rejoin = on;
    }
    state.emit_instances(&app);
}

#[tauri::command]
fn instance_set_muted(app: AppHandle, state: S<'_>, pid: u32, on: bool) {
    if let Some(i) = state.instances.lock().unwrap().iter_mut().find(|i| i.pid == pid) {
        i.muted = on;
    }
    winextra::set_muted(&[(pid, on)]);
    state.emit_instances(&app);
}

/// Every open Roblox client, Umbra's or not: main first, then the rest in
/// launch order, then clients Umbra didn't start.
fn all_client_pids(state: &AppState) -> Vec<u32> {
    let main = state.main_id();
    let mut tracked: Vec<(bool, u64, u32)> = state
        .instances
        .lock()
        .unwrap()
        .iter()
        .map(|i| (Some(i.user_id) != main, i.started_at, i.pid))
        .collect();
    tracked.sort();
    let mut pids: Vec<u32> = tracked.into_iter().map(|(_, _, p)| p).collect();
    let mut sys = System::new();
    let mut others: Vec<u32> = launch::roblox_pids(&mut sys).into_iter().filter(|p| !pids.contains(p)).collect();
    others.sort();
    pids.extend(others);
    pids
}

/// Arranges every running client on the screen under the mouse: an even
/// grid, or the main account large on the left with the others stacked beside it.
#[tauri::command]
fn tile_windows(state: S<'_>, main_focus: bool) -> Res<usize> {
    let pids = all_client_pids(&state);
    if pids.is_empty() {
        return Err("No Roblox clients are open".into());
    }
    let n = winextra::tile(&pids, main_focus);
    if n == 0 {
        return Err("Couldn't find any Roblox windows to arrange".into());
    }
    Ok(n)
}

/// Minimizes every Roblox window, or restores them all and brings them to the front.
#[tauri::command]
fn clients_show(state: S<'_>, minimize: bool) -> Res<usize> {
    let pids = all_client_pids(&state);
    match winextra::show_all(&pids, minimize) {
        0 => Err("No Roblox windows are open".into()),
        n => Ok(n),
    }
}

/// Frees the memory Windows lets each client give back (it refills as needed).
/// Returns how many MB were released.
#[tauri::command]
fn clients_trim(state: S<'_>) -> Res<u64> {
    let pids = all_client_pids(&state);
    if pids.is_empty() {
        return Err("No Roblox clients are open".into());
    }
    Ok(trim_pids(&pids))
}

fn trim_pids(pids: &[u32]) -> u64 {
    let mut sys = System::new();
    let ids: Vec<sysinfo::Pid> = pids.iter().map(|p| sysinfo::Pid::from_u32(*p)).collect();
    let mem = |sys: &mut System| -> u64 {
        sys.refresh_processes(sysinfo::ProcessesToUpdate::Some(&ids), true);
        ids.iter().filter_map(|p| sys.process(*p)).map(|p| p.memory()).sum()
    };
    let before = mem(&mut sys);
    for pid in pids {
        launch::trim_memory(*pid);
    }
    let after = mem(&mut sys);
    before.saturating_sub(after) / (1024 * 1024)
}

/// Runs the anti-AFK cycle on every client, then trims their memory.
async fn run_anti_afk(state: &Arc<AppState>, fast: bool) -> usize {
    let pids = all_client_pids(state);
    if pids.is_empty() {
        return 0;
    }
    let p2 = pids.clone();
    let n = tauri::async_runtime::spawn_blocking(move || winextra::anti_afk(&p2, fast))
        .await
        .unwrap_or(0);
    trim_pids(&pids);
    let t = now();
    for i in state.instances.lock().unwrap().iter_mut() {
        i.last_active = t;
        i.idle_notified = false;
    }
    n
}

#[tauri::command]
async fn anti_afk_now(app: AppHandle, state: S<'_>) -> Res<usize> {
    let state: Arc<AppState> = state.inner().clone();
    let n = run_anti_afk(&state, true).await;
    state.emit_instances(&app);
    if n == 0 {
        return Err("No Roblox windows are open".into());
    }
    Ok(n)
}

/// The frame rate a client launched now would get.
fn fps_cap_for(state: &AppState, low_power: bool) -> u32 {
    state.store.read(|d| {
        let s = &d.settings;
        if low_power {
            s.alt_fps
        } else if s.low_power_alts {
            s.main_fps
        } else {
            s.fps_cap.unwrap_or(0)
        }
    })
}

const LOGO: &str = "https://raw.githubusercontent.com/larpq/umbra/main/src-tauri/icons/128x128@2x.png";

/// Tells the user something happened: the island right away, and a sound and
/// the Discord webhook through `flush_alerts`, which batches events.
/// `kind`: "kick" | "crash" | "closed" | "rejoin" | "launch" | "test".
async fn notify(app: &AppHandle, state: &AppState, kind: &str, title: &str, detail: &str) -> Res<()> {
    let _ = app.emit("island-event", format!("{title}{}{detail}", if detail.is_empty() { "" } else { " · " }));
    *state.island_until.lock().unwrap() = now() + 5;
    if kind == "test" {
        return post_alerts(state, vec![(kind.into(), title.into(), detail.into())]).await;
    }
    state.alerts.lock().unwrap().push((kind.into(), title.into(), detail.into()));
    Ok(())
}

/// Every few seconds, sends what `notify` queued as one message: one beep and
/// one mention for any number of clients, so a server shutdown that drops ten
/// alts at once is a single alert.
async fn flush_alerts(state: &AppState) {
    static FIRST: Mutex<u64> = Mutex::new(0);
    static LAST_POST: Mutex<u64> = Mutex::new(0);
    let t = now();
    let batch = {
        let mut q = state.alerts.lock().unwrap();
        let mut first = FIRST.lock().unwrap();
        if q.is_empty() {
            *first = 0;
            return;
        }
        if *first == 0 {
            *first = t;
        }
        // Wait a few seconds for the rest of a burst, and post at most twice
        // a minute.
        if t - *first < 8 || t - *LAST_POST.lock().unwrap() < 30 {
            return;
        }
        *first = 0;
        std::mem::take(&mut *q)
    };
    *LAST_POST.lock().unwrap() = t;
    let _ = post_alerts(state, batch).await;
}

async fn post_alerts(state: &AppState, batch: Vec<(String, String, String)>) -> Res<()> {
    let s = state.store.read(|d| d.settings.clone());
    let is_problem = |k: &str| k == "kick" || k == "crash" || k == "closed";
    let pings = |k: &str| k == "kick" || k == "crash" || k == "test";
    if s.kick_sound && batch.iter().any(|(k, _, _)| is_problem(k)) {
        winextra::beep();
    }
    let wanted: Vec<_> = batch
        .into_iter()
        .filter(|(k, _, _)| {
            is_problem(k) || k == "test" || (k == "rejoin" && s.notify_rejoin) || (k == "launch" && s.notify_launch)
        })
        .collect();
    let url = s.webhook_url.trim();
    if wanted.is_empty() || url.is_empty() {
        return Ok(());
    }
    let id = s.discord_user_id.trim();
    let ping = wanted.iter().any(|(k, _, _)| pings(k)) && !id.is_empty() && id.chars().all(|c| c.is_ascii_digit());
    let mention = if ping { format!("<@{id}>") } else { String::new() };
    let color_of = |k: &str| match k {
        "kick" | "crash" => 0xff6b6b,
        "closed" | "rejoin" => 0xfbbf24,
        _ => 0x34d399,
    };
    let color = wanted.iter().map(|(k, _, _)| color_of(k)).find(|c| *c == 0xff6b6b).unwrap_or_else(|| color_of(&wanted[0].0));
    let (title, desc) = if wanted.len() == 1 {
        (wanted[0].1.clone(), wanted[0].2.clone())
    } else {
        let count = |k: &str| wanted.iter().filter(|(x, _, _)| x == k).count();
        let mut parts = Vec::new();
        for (k, word) in [("crash", "crashed"), ("kick", "kicked"), ("closed", "closed"), ("rejoin", "rejoined"), ("launch", "launches")] {
            let n = count(k);
            if n > 0 {
                parts.push(format!("{n} {word}"));
            }
        }
        let mut lines = String::new();
        for (_, t, d) in &wanted {
            let line = format!("**{t}** · {d}\n");
            if lines.len() + line.len() > 3900 {
                lines.push('…');
                break;
            }
            lines.push_str(&line);
        }
        (parts.join(", "), lines)
    };
    let body = serde_json::json!({
        "username": "Umbra",
        "avatar_url": LOGO,
        "content": mention,
        "allowed_mentions": { "users": if ping { vec![id.to_string()] } else { vec![] } },
        "embeds": [{ "title": title, "description": desc, "color": color, "timestamp": chrono_now() }],
    });
    state.api.post_webhook(url, &body).await.map_err(e)
}

/// Readable text for a Windows crash code.
fn crash_text(c: u32) -> String {
    let name = match c {
        0xC000_0005 => "access violation",
        0xC000_0409 => "stack buffer overrun",
        0xC000_0374 => "heap corruption",
        0xC000_00FD => "stack overflow",
        0xC000_0017 | 0xC000_012D => "out of memory",
        0xC000_013A => "stopped with Ctrl+C",
        _ => "crash",
    };
    format!("{name} ({c:#x})")
}

fn chrono_now() -> String {
    // RFC 3339 in UTC without pulling in a date library.
    let t = now() as i64;
    let (days, rem) = (t.div_euclid(86_400), t.rem_euclid(86_400));
    let (h, m, sec) = (rem / 3600, (rem % 3600) / 60, rem % 60);
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mo = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(mo <= 2);
    format!("{y:04}-{mo:02}-{d:02}T{h:02}:{m:02}:{sec:02}Z")
}

#[tauri::command]
async fn webhook_test(app: AppHandle, state: S<'_>) -> Res<()> {
    let state: Arc<AppState> = state.inner().clone();
    notify(&app, &state, "test", "Umbra is connected", "Kicks, disconnects and crashes will be posted here.").await
}

#[tauri::command]
fn island_stats(state: S<'_>) -> (usize, usize, f32, u64, bool, bool) {
    let launching = state.launches.load(Ordering::SeqCst) > 0;
    let throttle = state.store.read(|d| d.settings.alt_throttle);
    let list = state.instances.lock().unwrap();
    let active = list.iter().filter(|i| i.in_server != Some(false)).count();
    let cpu = list.iter().map(|i| i.cpu).sum();
    let ram = list.iter().map(|i| i.ram_mb).sum();
    (list.len(), active, cpu, ram, throttle, launching)
}

/// Flips the live alt CPU cap. The next upkeep tick (about 3 seconds) applies
/// or lifts it; the main window's settings page is told to reload.
#[tauri::command]
fn throttle_toggle(app: AppHandle, state: S<'_>) -> Res<bool> {
    let mut on = false;
    state
        .store
        .write(|d| {
            d.settings.alt_throttle = !d.settings.alt_throttle;
            on = d.settings.alt_throttle;
        })
        .map_err(e)?;
    let _ = app.emit("settings-changed", ());
    Ok(on)
}

#[tauri::command]
fn island_action(app: AppHandle, state: S<'_>, action: String) {
    let st: Arc<AppState> = state.inner().clone();
    if action == "afk" {
        tauri::async_runtime::spawn(async move {
            let n = run_anti_afk(&st, true).await;
            let _ = app.emit("island-event", format!("Anti-AFK done for {n}"));
        });
        return;
    }
    std::thread::spawn(move || {
        let pids = all_client_pids(&st);
        match action.as_str() {
            "tile" => drop(winextra::tile(&pids, false)),
            "focus" => drop(winextra::tile(&pids, true)),
            "minimize" => drop(winextra::show_all(&pids, true)),
            "front" => drop(winextra::show_all(&pids, false)),
            _ => {}
        }
    });
}

#[tauri::command]
fn presence_list(state: S<'_>) -> HashMap<u64, roblox::Presence> {
    state.presence.lock().unwrap().clone()
}

/// Asks Roblox where every account is. One request through the main account
/// covers its friends (use "Add each other"); accounts it can't see clearly
/// are checked with their own session.
async fn refresh_presence(app: &AppHandle, state: &Arc<AppState>) {
    let ids: Vec<u64> = state.store.read(|d| d.accounts.iter().map(|a| a.user_id).collect());
    let Some(main) = state.main_id() else { return };
    if ids.is_empty() {
        return;
    }
    let mut map = HashMap::new();
    if let Ok(c) = state.cookie(main) {
        for chunk in ids.chunks(100) {
            if let Ok(m) = state.api.presences(chunk, &c).await {
                map.extend(m);
            }
        }
    }
    let running: HashSet<u64> = state.instances.lock().unwrap().iter().map(|i| i.user_id).collect();
    for id in &ids {
        let p = map.get(id);
        let unclear = match p {
            None => true,
            Some(p) => (p.kind == "in_game" && p.job_id.is_none()) || (running.contains(id) && p.kind != "in_game"),
        };
        if unclear && *id != main {
            if let Ok(c) = state.cookie(*id) {
                if let Ok(m) = state.api.presences(&[*id], &c).await {
                    map.extend(m);
                }
            }
        }
    }
    let changed = !map.is_empty() && {
        let mut cur = state.presence.lock().unwrap();
        let changed = *cur != map;
        *cur = map.clone();
        changed
    };
    if changed {
        let _ = app.emit("presence", map.clone());
    }

}

/// Checks each client against its own log (and presence as a fallback):
/// in a server or not, which game, and whether it was kicked.
async fn check_clients(app: &AppHandle, state: &Arc<AppState>) {
    {
        let st = state.clone();
        let _ = tauri::async_runtime::spawn_blocking(move || st.logs.lock().unwrap().refresh()).await;
    }
    let map = state.presence.lock().unwrap().clone();
    let mut emit = false;
    let mut kicked: Vec<(String, Option<String>, String)> = Vec::new();
    let mut joined = false;
    let t = now();
    let mut renamed = Vec::new();
    let mut drop_out = Vec::new();
    {
        let mut list = state.instances.lock().unwrap();
        let logs = state.logs.lock().unwrap();
        for i in list.iter_mut() {
            // The client's own log is the most reliable source; Roblox's
            // presence fills in when there is no log for this client.
            let log = logs.state_for(i.user_id, i.started_at);
            let log_left = log == Some(rbxlogs::State::Left);
            let (inside, where_) = match log {
                Some(rbxlogs::State::InServer { place_id, job_id }) => (Some(true), Some((place_id, job_id))),
                Some(rbxlogs::State::Joining { .. }) => (None, None),
                Some(rbxlogs::State::Left) => (Some(false), None),
                None => match map.get(&i.user_id) {
                    Some(p) if p.kind == "in_game" => (Some(true), p.place_id.zip(p.job_id.clone())),
                    Some(_) => (Some(false), None),
                    None => (None, None),
                },
            };
            let Some(inside) = inside else {
                i.out_since = None;
                continue;
            };
            if i.in_server != Some(inside) {
                if inside {
                    joined = true;
                    i.kicked = None;
                }
                i.in_server = Some(inside);
                emit = true;
            }
            if inside {
                i.out_since = None;
                if let Some((place, job)) = where_ {
                    // Follow teleports and joins into other places.
                    if i.target.place_id() != Some(place) {
                        renamed.push((i.pid, place));
                    }
                    if !i.target.is_private() {
                        let next = Target::Server { place_id: place, job_id: job };
                        if i.target != next {
                            i.target = next;
                            emit = true;
                        }
                    }
                }
            } else {
                let since = *i.out_since.get_or_insert(t);
                // The log says it left but the window is still open a few
                // seconds later: that's a kick or disconnect screen, not the
                // user closing Roblox.
                if log_left && i.kicked.is_none() && t.saturating_sub(since) >= 4 {
                    let why = rbxlogs::reason_text(logs.reason_for(i.user_id, i.started_at));
                    i.kicked = Some(why.clone());
                    kicked.push((i.username.clone(), i.place_name.clone(), why));
                    emit = true;
                }
                // Disconnected but the window is still open: close it so
                // auto-rejoin starts it again.
                let wait = if i.kicked.is_some() { 8 } else { 90 };
                if i.auto_rejoin && t.saturating_sub(since) >= wait && t.saturating_sub(i.started_at) >= 60 {
                    if let Some(place) = i.target.place_id() {
                        if !i.target.is_private() {
                            i.target = Target::Game { place_id: place };
                        }
                    }
                    drop_out.push((i.pid, i.username.clone()));
                    i.out_since = None;
                }
            }
        }
    }
    if joined {
        let mode = state.store.read(|d| d.settings.auto_arrange.clone());
        if mode != "off" {
            *state.arrange_due.lock().unwrap() = Some(now() + 3);
        }
    }
    for (name, game, why) in kicked {
        let title = format!("{name} dropped out");
        let detail = match game {
            Some(g) => format!("{why} in {g}"),
            None => why,
        };
        let _ = notify(app, state, "kick", &title, &detail).await;
    }
    for (pid, name) in drop_out {
        let _ = app.emit("toast", format!("{name} isn't in a server anymore, rejoining"));
        std::thread::spawn(move || close_clients(&[pid]));
    }
    for (pid, place) in renamed {
        if let Ok(g) = state.api.game_detail(place).await {
            if let Some(i) = state.instances.lock().unwrap().iter_mut().find(|i| i.pid == pid) {
                i.place_name = Some(g.name);
                i.place_icon = g.icon;
            }
            emit = true;
        }
    }
    if emit {
        state.emit_instances(app);
    }
}


/// Finds Roblox clients Umbra isn't tracking (started elsewhere, or lost
/// track of) and, when presence makes it clear, matches one to the account
/// playing in it. The main account is matched first.
async fn adopt_untracked(app: &AppHandle, state: &Arc<AppState>) {
    let mut sys = System::new();
    let alive = launch::roblox_pids(&mut sys);
    let (tracked_users, untracked): (HashSet<u64>, Vec<u32>) = {
        let list = state.instances.lock().unwrap();
        let claimed = state.claimed.lock().unwrap();
        let users = list.iter().map(|i| i.user_id).collect();
        let t = now();
        let un = alive
            .iter()
            .filter(|p| !list.iter().any(|i| i.pid == **p) && !claimed.contains(p))
            // Leave clients that a launch may still be waiting for.
            .filter(|p| {
                sys.process(sysinfo::Pid::from_u32(**p))
                    .is_some_and(|pr| t.saturating_sub(pr.start_time()) > 200)
            })
            .copied()
            .collect();
        (users, un)
    };
    if untracked.is_empty() {
        return;
    }
    let main = state.main_id();
    // Clients whose command line names one of Umbra's launches.
    let ids = state.launch_ids.lock().unwrap().clone();
    let mut by_id: Option<(u32, u64)> = None;
    for p in &untracked {
        let cmd = launch::cmdline(&mut sys, *p);
        if let Some((_, (u, _))) = ids.iter().find(|(k, (u, _))| cmd.contains(&k.to_string()) && !tracked_users.contains(u)) {
            by_id = Some((*p, *u));
            break;
        }
    }
    if let Some((pid, user_id)) = by_id {
        let from_log = match state.logs.lock().unwrap().state_for(user_id, 0) {
            Some(rbxlogs::State::InServer { place_id, job_id }) => Some((place_id, job_id)),
            _ => None,
        };
        let found = match from_log {
            Some(x) => Some(x),
            None => match state.cookie(user_id) {
                Ok(c) => state.api.in_game(user_id, &c).await,
                Err(_) => None,
            },
        };
        let (place, job) = found.unwrap_or((0, String::new()));
        adopt(app, state, pid, user_id, place, job).await;
        return;
    }
    let mut accounts: Vec<u64> = state.store.read(|d| d.accounts.iter().map(|a| a.user_id).collect());
    accounts.retain(|u| !tracked_users.contains(u));
    accounts.sort_by_key(|u| Some(*u) != main);
    let mut playing = Vec::new();
    for u in accounts {
        if let Ok(c) = state.cookie(u) {
            if let Some((place, job)) = state.api.in_game(u, &c).await {
                playing.push((u, place, job));
            }
        }
    }
    // Only match when it's unambiguous: one unknown client and one account
    // playing, or the main account with exactly one unknown client.
    let pick = match (untracked.len(), playing.len()) {
        (1, 1) => Some((untracked[0], playing.remove(0))),
        (1, _) if playing.first().is_some_and(|p| Some(p.0) == main) => Some((untracked[0], playing.remove(0))),
        _ => None,
    };
    let Some((pid, (user_id, place, job))) = pick else { return };
    adopt(app, state, pid, user_id, place, job).await;
}

async fn adopt(app: &AppHandle, state: &Arc<AppState>, pid: u32, user_id: u64, place: u64, job: String) {
    let main = state.main_id();
    let username = state.store.read(|d| {
        d.accounts
            .iter()
            .find(|a| a.user_id == user_id)
            .map(|a| a.alias.clone().unwrap_or_else(|| a.username.clone()))
            .unwrap_or_default()
    });
    let (place_name, place_icon) = match state.api.game_detail(place).await {
        Ok(g) if place != 0 => (Some(g.name), g.icon),
        _ => (None, None),
    };
    let alt = main.is_some() && main != Some(user_id);
    let (low_power, muted) = state
        .store
        .read(|d| (d.settings.low_power_alts && (alt || d.settings.all_low), d.settings.mute_alts && alt));
    state.claimed.lock().unwrap().insert(pid);
    state.instances.lock().unwrap().push(Instance {
        pid,
        user_id,
        username,
        // Unknown place for now: the next status check fills it in.
        target: if place == 0 { Target::Follow { user_id } } else { Target::Server { place_id: place, job_id: job } },
        place_name,
        place_icon,
        started_at: now(),
        auto_rejoin: false,
        low_power,
        muted,
        in_server: Some(true),
        out_since: None,
        cpu: 0.0,
        ram_mb: 0,
        fps_cap: 0,
        kicked: None,
        last_active: now(),
        idle_notified: false,
    });
    state.emit_instances(app);
}

/// Per-tick upkeep for every client: CPU and memory figures, the window
/// title, the live CPU cap for alts, and a handle for reading its exit code.
fn client_upkeep(state: &AppState) {
    static SYS: Mutex<Option<System>> = Mutex::new(None);
    let (throttle_on, pct) = state.store.read(|d| (d.settings.alt_throttle, d.settings.alt_throttle_pct));
    let main = state.main_id();
    // Roblox needs its full CPU while it starts and loads in, so a client is
    // only capped once it's in a server and has been running for a minute.
    let settled: std::collections::HashSet<u32> = state
        .instances
        .lock()
        .unwrap()
        .iter()
        .filter(|i| i.in_server == Some(true) && now().saturating_sub(i.started_at) >= 60)
        .map(|i| i.pid)
        .collect();
    let list: Vec<(u32, u64, String)> =
        state.instances.lock().unwrap().iter().map(|i| (i.pid, i.user_id, i.username.clone())).collect();
    if list.is_empty() {
        return;
    }
    let ncpu = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1) as f32;
    let mut guard = SYS.lock().unwrap();
    let sys = guard.get_or_insert_with(System::new);
    let pids: Vec<sysinfo::Pid> = list.iter().map(|(p, _, _)| sysinfo::Pid::from_u32(*p)).collect();
    sys.refresh_processes_specifics(
        sysinfo::ProcessesToUpdate::Some(&pids),
        true,
        sysinfo::ProcessRefreshKind::nothing().with_cpu().with_memory(),
    );
    let mut stats = HashMap::new();
    for (pid, user, name) in &list {
        if let Some(p) = sys.process(sysinfo::Pid::from_u32(*pid)) {
            stats.insert(*pid, (p.cpu_usage() / ncpu, p.memory() / (1024 * 1024)));
        }
        winextra::watch_exit(*pid);
        winextra::set_title(*pid, &format!("Roblox · {name}"));
        let alt = main.is_some() && main != Some(*user);
        winextra::throttle(*pid, (throttle_on && alt && settled.contains(pid)).then_some(pct.clamp(1, 100)));
    }
    drop(guard);
    for i in state.instances.lock().unwrap().iter_mut() {
        if let Some((c, m)) = stats.get(&i.pid) {
            i.cpu = *c;
            i.ram_mb = *m;
        }
    }
}

/// Keeps each client's mute in line with its setting. Runs repeatedly because
/// a client's audio session only appears once it first plays sound.
fn apply_mutes(state: &AppState) {
    let list: Vec<(u32, bool)> = state.instances.lock().unwrap().iter().map(|i| (i.pid, i.muted)).collect();
    if !list.is_empty() {
        winextra::set_muted(&list);
    }
}

/// If the main account's public server has dropped below the minimum, moves
/// the main and every client in the same game to a busier one.
async fn check_auto_hop(app: &AppHandle, state: &Arc<AppState>) {
    let (on, min) = state.store.read(|d| (d.settings.auto_hop, d.settings.auto_hop_min_players));
    let Some(main) = state.main_id().filter(|_| on) else { return };
    let (main_inst, group): (Option<Instance>, Vec<u32>) = {
        let list = state.instances.lock().unwrap();
        let m = list.iter().find(|i| i.user_id == main).cloned();
        let place = m.as_ref().and_then(|i| i.target.place_id());
        let g = list
            .iter()
            .filter(|i| place.is_some() && i.target.place_id() == place && !i.target.is_private())
            .map(|i| i.pid)
            .collect();
        (m, g)
    };
    let Some(m) = main_inst else { return };
    // Give a fresh server a few minutes to fill before judging it.
    if m.target.is_private() || now().saturating_sub(m.started_at) < 240 {
        return;
    }
    let Ok(cookie) = state.cookie(main) else { return };
    let Some((place, job)) = state.api.in_game(main, &cookie).await else { return };
    let mut cursor = None;
    let mut playing = None;
    for _ in 0..3 {
        let Ok(page) = state.api.servers_sorted(place, cursor.clone(), true).await else { return };
        if let Some(sv) = page.servers.iter().find(|sv| sv.id == job) {
            playing = Some(sv.playing);
            break;
        }
        // Pages are emptiest first: once they pass the minimum, the main's
        // server can't be below it.
        if page.servers.last().is_some_and(|sv| sv.playing >= min as u64) {
            return;
        }
        match page.next {
            Some(n) => cursor = Some(n),
            None => return,
        }
    }
    let Some(playing) = playing.filter(|p| *p < min as u64) else { return };
    let _ = app.emit(
        "toast",
        format!("Server down to {playing} players, hopping {} client(s)", group.len()),
    );
    if let Err(err) = hop_group(app, state, group).await {
        let _ = app.emit("toast", format!("Auto-hop failed: {err}"));
    }
}

/// Marks the focused client as active while the user is giving input, and
/// sends one reminder per idle stretch before Roblox's 20-minute AFK kick.
fn check_idle(app: &AppHandle, state: &AppState) {
    let (on, minutes) = state.store.read(|d| (d.settings.idle_reminder, d.settings.idle_minutes));
    let fg = launch::foreground_pid();
    let typing = launch::idle_ms() < 5_000;
    let t = now();
    let mut alerts = Vec::new();
    {
        let mut list = state.instances.lock().unwrap();
        for i in list.iter_mut() {
            if Some(i.pid) == fg && typing {
                i.last_active = t;
                i.idle_notified = false;
            } else if on && !i.idle_notified && t.saturating_sub(i.last_active) >= minutes as u64 * 60 {
                i.idle_notified = true;
                alerts.push(i.username.clone());
            }
        }
    }
    for name in alerts {
        let body = format!("{name} has been idle for {minutes} minutes. Roblox disconnects idle players at 20.");
        let _ = app
            .notification()
            .builder()
            .title("Roblox client idle")
            .body(&body)
            .show();
        let _ = app.emit("toast", body);
    }
}

/// Background loop: notices closed or crashed clients and rejoins them when
/// auto-rejoin is on (at most 5 times in 10 minutes per account).
fn start_watcher(app: AppHandle, state: Arc<AppState>) {
    tauri::async_runtime::spawn(async move {
        let mut sys = System::new();
        let mut tick: u64 = 0;
        let mut afk_due: Option<u64> = None;
        let mut afk_warned = false;
        loop {
            tokio::time::sleep(Duration::from_secs(3)).await;
            tick += 1;
            update_presence(&state);
            check_idle(&app, &state);
            {
                let st = state.clone();
                let mutes = tick.is_multiple_of(2);
                let _ = tauri::async_runtime::spawn_blocking(move || {
                    if mutes {
                        apply_mutes(&st);
                    }
                    client_upkeep(&st);
                })
                .await;
            }
            if !state.instances.lock().unwrap().is_empty() {
                state.emit_instances(&app);
            }
            // Every 3 s: what each client's log says (kicks, joins, teleports).
            {
                let (a, st) = (app.clone(), state.clone());
                tauri::async_runtime::spawn(async move { check_clients(&a, &st).await });
            }
            // Auto-arrange a moment after a client gets into a server.
            let due = *state.arrange_due.lock().unwrap();
            if due.is_some_and(|d| now() >= d) {
                *state.arrange_due.lock().unwrap() = None;
                let mode = state.store.read(|d| d.settings.auto_arrange.clone());
                let st = state.clone();
                std::thread::spawn(move || {
                    let pids = all_client_pids(&st);
                    match mode.as_str() {
                        "tile" => drop(winextra::tile(&pids, false)),
                        "focus" => drop(winextra::tile(&pids, true)),
                        _ => {}
                    }
                });
            }
            // Every 15 s: where is every account, really?
            if tick % 5 == 2 {
                let (a, st) = (app.clone(), state.clone());
                tauri::async_runtime::spawn(async move { refresh_presence(&a, &st).await });
            }
            // Every 30 s: pick up clients Umbra isn't tracking.
            if tick % 10 == 5 {
                let (a, st) = (app.clone(), state.clone());
                tauri::async_runtime::spawn(async move { adopt_untracked(&a, &st).await });
            }
            // Timed anti-AFK cycle, with a 30 s heads-up.
            let (afk_on, afk_min) = state.store.read(|d| (d.settings.anti_afk_auto, d.settings.anti_afk_minutes));
            let has_clients = !state.instances.lock().unwrap().is_empty();
            if !afk_on || !has_clients {
                afk_due = None;
            } else {
                let t = now();
                let due = *afk_due.get_or_insert(t + afk_min.max(1) as u64 * 60);
                if !afk_warned && t + 30 >= due {
                    afk_warned = true;
                    let _ = app.emit("toast", "Anti-AFK cycle in 30 seconds");
                }
                if t >= due {
                    afk_due = Some(t + afk_min.max(1) as u64 * 60);
                    afk_warned = false;
                    let n = run_anti_afk(&state, false).await;
                    let _ = app.emit("toast", format!("Anti-AFK done for {n} client(s)"));
                    state.emit_instances(&app);
                }
            }
            // Every 90 s: auto-hop off an emptying server.
            if tick.is_multiple_of(30) {
                let (a, st) = (app.clone(), state.clone());
                tauri::async_runtime::spawn(async move { check_auto_hop(&a, &st).await });
            }
            // Every 30 s: refresh the main account's server for Discord.
            if tick % 10 == 1 {
                let main = state.main_id();
                let playing = main.filter(|m| state.instances.lock().unwrap().iter().any(|i| i.user_id == *m));
                let rpc_on = state.store.read(|d| d.settings.discord_rpc && d.settings.discord_join_button);
                if let (Some(m), true) = (playing, rpc_on) {
                    if let Ok(c) = state.cookie(m) {
                        *state.main_job.lock().unwrap() = state.api.in_game(m, &c).await;
                    }
                }
            }
            // Every 60 s: trim memory of low-power clients.
            if tick.is_multiple_of(20) {
                let pids: Vec<u32> = state
                    .instances
                    .lock()
                    .unwrap()
                    .iter()
                    .filter(|i| i.low_power)
                    .map(|i| i.pid)
                    .collect();
                for pid in pids {
                    launch::trim_memory(pid);
                }
            }
            let alive = launch::roblox_pids(&mut sys);
            // Remember each client's windows; clear tray icons of exited ones.
            {
                let alive2 = alive.clone();
                let st = state.clone();
                let _ = tauri::async_runtime::spawn_blocking(move || {
                    let gone: Vec<isize> = {
                        let mut map = st.client_windows.lock().unwrap();
                        for pid in &alive2 {
                            let wins = winextra::windows_of(*pid);
                            let known = map.entry(*pid).or_default();
                            for w in wins {
                                if !known.contains(&w) {
                                    known.push(w);
                                }
                            }
                        }
                        let dead: Vec<u32> = map.keys().filter(|p| !alive2.contains(p)).copied().collect();
                        dead.iter().filter_map(|p| map.remove(p)).flatten().collect()
                    };
                    if !gone.is_empty() {
                        winextra::forget_tray(&gone);
                    }
                })
                .await;
            }
            let dead: Vec<Instance> = {
                let mut list = state.instances.lock().unwrap();
                let mut claimed = state.claimed.lock().unwrap();
                // A bootstrapper sometimes restarts the client right after
                // launch: a young client that vanished while a new untracked
                // one appeared is the same client with a new process id.
                let t = now();
                for i in list.iter_mut().filter(|i| !alive.contains(&i.pid) && t.saturating_sub(i.started_at) < 180) {
                    let next = alive
                        .iter()
                        .filter(|p| !claimed.contains(p))
                        .filter_map(|p| {
                            sys.process(sysinfo::Pid::from_u32(*p))
                                .filter(|pr| pr.start_time() >= i.started_at)
                                .map(|pr| (pr.start_time(), *p))
                        })
                        .min();
                    if let Some((_, p)) = next {
                        claimed.insert(p);
                        i.pid = p;
                    }
                }
                drop(claimed);
                let (dead, live): (Vec<_>, Vec<_>) =
                    list.drain(..).partition(|i| !alive.contains(&i.pid));
                *list = live;
                dead
            };
            state.claimed.lock().unwrap().retain(|p| alive.contains(p));
            if alive.is_empty() {
                release_basic(&state);
            }
            if dead.is_empty() {
                continue;
            }
            state.emit_instances(&app);
            // Clients Umbra closes are removed from the list first, so these
            // all closed on their own. Only a Windows exception code (like
            // 0xC0000005) is a real crash; small codes such as 0xd are
            // Roblox's own exits (server shut down, Leave pressed, update).
            {
                let st2 = state.clone();
                let _ = tauri::async_runtime::spawn_blocking(move || st2.logs.lock().unwrap().refresh()).await;
            }
            for inst in &dead {
                let code = winextra::exit_code(inst.pid);
                if inst.kicked.is_some() {
                    continue;
                }
                let game = inst.place_name.as_ref().map(|g| format!(" in {g}")).unwrap_or_default();
                let reason = state.logs.lock().unwrap().reason_for(inst.user_id, inst.started_at);
                match code {
                    Some(c) if c >= 0xC000_0000 => {
                        let detail = format!("{}{game}", crash_text(c));
                        let _ = notify(&app, &state, "crash", &format!("{} crashed", inst.username), &detail).await;
                    }
                    Some(c) if c != 0 || reason.is_some() => {
                        let why = match reason {
                            Some(_) => rbxlogs::reason_text(reason),
                            None => format!("Roblox exited (code {c})"),
                        };
                        let _ = notify(&app, &state, "closed", &format!("{} closed", inst.username), &format!("{why}{game}")).await;
                    }
                    _ => {}
                }
            }
            for inst in dead.into_iter().filter(|i| i.auto_rejoin) {
                let allowed = {
                    let mut r = state.rejoins.lock().unwrap();
                    let v = r.entry(inst.user_id).or_default();
                    let t = now();
                    v.retain(|x| t - *x < 600);
                    if v.len() < 5 {
                        v.push(t);
                        true
                    } else {
                        false
                    }
                };
                if !allowed {
                    let _ = app.emit("toast", format!("Stopped rejoining {} after 5 tries", inst.username));
                    continue;
                }
                let app = app.clone();
                let state = state.clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(Duration::from_secs(5)).await;
                    let _ = app.emit("toast", format!("Rejoining {}", inst.username));
                    let _ = notify(&app, &state, "rejoin", &format!("Rejoining {}", inst.username), inst.place_name.as_deref().unwrap_or("")).await;
                    if let Err(err) = launch_one(&app, &state, inst.user_id, &inst.target, true).await {
                        let _ = app.emit("toast", format!("Rejoin failed for {}: {err}", inst.username));
                    }
                });
            }
        }
    });
}

// ---- Settings -------------------------------------------------------------

#[tauri::command]
fn settings_get(state: S<'_>) -> Settings {
    state.store.read(|d| d.settings.clone())
}

#[tauri::command]
fn settings_set(state: S<'_>, settings: Settings) -> Res<Option<String>> {
    let was_multi = state.store.read(|d| d.settings.multi_instance);
    state
        .store
        .write(|d| d.settings = settings.clone())
        .map_err(e)?;
    if was_multi && !settings.multi_instance {
        launch::disable_multi_instance();
    }
    // Write Roblox flags right away so a client started elsewhere picks them up too.
    let _ = rbxsettings::apply_flags(&settings);
    if settings.multi_instance && !launch::multi_instance_active() {
        let mut sys = System::new();
        let running = !launch::roblox_pids(&mut sys).is_empty();
        if let Ok(launch::Lock::HeldElsewhere) = launch::enable_multi_instance() {
            if running {
                return Ok(Some("Multi-instance turns on once every Roblox window is closed.".into()));
            }
        }
    }
    Ok(None)
}

#[derive(Serialize)]
struct Status {
    multi_instance_active: bool,
    roblox_running: usize,
}

#[tauri::command]
fn status(state: S<'_>) -> Status {
    let mut sys = System::new();
    let running = launch::roblox_pids(&mut sys).len();
    let wanted = state.store.read(|d| d.settings.multi_instance);
    let mut active = launch::multi_instance_active();
    if wanted && !active {
        // Retry quietly, e.g. after the user closed an old Roblox window.
        if let Ok(lock) = launch::enable_multi_instance() {
            active = matches!(lock, launch::Lock::Owned)
                || (matches!(lock, launch::Lock::HeldElsewhere) && running == 0);
        }
    }
    Status {
        multi_instance_active: active,
        roblox_running: running,
    }
}

fn show_main(app: &AppHandle) {
    let w = match app.get_webview_window("main") {
        Some(w) => w,
        // Low-usage mode unloads the window when it's hidden: rebuild it.
        None => {
            let Some(cfg) = app.config().app.windows.iter().find(|w| w.label == "main").cloned() else { return };
            match tauri::WebviewWindowBuilder::from_config(app, &cfg).and_then(|b| b.build()) {
                Ok(w) => w,
                Err(_) => return,
            }
        }
    };
    let _ = w.show();
    let _ = w.unminimize();
    let _ = w.set_focus();
}

/// The island: a small overlay at the top centre of the main screen that
/// opens when the cursor touches the top edge there, or briefly on events.
/// It never takes focus from the game.
fn setup_island(app: &AppHandle, state: Arc<AppState>) -> tauri::Result<()> {
    let win = tauri::WebviewWindowBuilder::new(app, "island", tauri::WebviewUrl::App("index.html".into()))
        .title("Umbra island")
        .decorations(false)
        .transparent(true)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        .shadow(false)
        .focused(false)
        .visible(false)
        .inner_size(420.0, 132.0)
        .build()?;
    if let Some(m) = win.primary_monitor()? {
        let size = win.outer_size()?;
        let x = m.position().x + (m.size().width as i32 - size.width as i32) / 2;
        win.set_position(tauri::PhysicalPosition { x, y: m.position().y })?;
    }
    #[cfg(windows)]
    let hwnd = win.hwnd().map(|h| h.0 as isize).unwrap_or(0);
    #[cfg(not(windows))]
    let hwnd = 0isize;
    winextra::make_overlay(hwnd);

    let app = app.clone();
    std::thread::spawn(move || {
        let mut open = false;
        let mut close_at: Option<std::time::Instant> = None;
        loop {
            std::thread::sleep(Duration::from_millis(70));
            let Some(win) = app.get_webview_window("island") else { return };
            let enabled = state.store.read(|d| d.settings.island);
            let (x, y, sw) = winextra::cursor();
            let (pos, size) = match (win.outer_position(), win.outer_size()) {
                (Ok(p), Ok(s)) => (p, s),
                _ => continue,
            };
            let center = pos.x + size.width as i32 / 2;
            let _ = sw;
            let at_top = y <= pos.y + 3 && (x - center).abs() < 170;
            let over = x >= pos.x - 12 && x <= pos.x + size.width as i32 + 12 && y <= pos.y + size.height as i32 + 12;
            let flash = now() < *state.island_until.lock().unwrap();
            let want = enabled && (at_top || (open && over) || flash);
            if want {
                if close_at.take().is_some() {
                    // The cursor came back while it was closing: open it again.
                    let _ = app.emit_to("island", "island-open", true);
                }
                if !open {
                    open = true;
                    winextra::show_quiet(hwnd, true);
                    let _ = app.emit_to("island", "island-open", true);
                }
            } else if open {
                match close_at {
                    None => {
                        close_at = Some(std::time::Instant::now() + Duration::from_millis(300));
                        let _ = app.emit_to("island", "island-open", false);
                    }
                    Some(t) if std::time::Instant::now() >= t => {
                        open = false;
                        close_at = None;
                        winextra::show_quiet(hwnd, false);
                    }
                    _ => {}
                }
            }
        }
    });
    Ok(())
}

fn setup_tray(app: &tauri::App) -> tauri::Result<()> {
    use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
    use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};

    let show = MenuItem::with_id(app, "show", "Open Umbra", true, None::<&str>)?;
    let close_all = MenuItem::with_id(app, "close_all", "Close all Roblox clients", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit Umbra", true, None::<&str>)?;
    // Window tools, so they work without opening the window.
    let tile = MenuItem::with_id(app, "tile", "Tile windows", true, None::<&str>)?;
    let focus = MenuItem::with_id(app, "tile_main", "Tile: main focus", true, None::<&str>)?;
    let min = MenuItem::with_id(app, "minimize", "Minimize all", true, None::<&str>)?;
    let front = MenuItem::with_id(app, "front", "Bring all to front", true, None::<&str>)?;
    let afk = MenuItem::with_id(app, "afk", "Anti-AFK now", true, None::<&str>)?;
    let trim = MenuItem::with_id(app, "trim", "Trim RAM", true, None::<&str>)?;
    let sep = PredefinedMenuItem::separator(app)?;
    let sep2 = PredefinedMenuItem::separator(app)?;
    let sep3 = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(
        app,
        &[&show, &sep, &tile, &focus, &min, &front, &afk, &trim, &sep2, &close_all, &sep3, &quit],
    )?;

    let mut builder = TrayIconBuilder::with_id("umbra")
        .tooltip("Umbra")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, ev| match ev.id().as_ref() {
            "show" => show_main(app),
            "close_all" => {
                if let Some(state) = app.try_state::<Arc<AppState>>() {
                    close_all_clients(app, &state);
                }
            }
            "tile" | "tile_main" | "minimize" | "front" | "trim" => {
                if let Some(state) = app.try_state::<Arc<AppState>>() {
                    let pids = all_client_pids(&state);
                    match ev.id().as_ref() {
                        "tile" => drop(winextra::tile(&pids, false)),
                        "tile_main" => drop(winextra::tile(&pids, true)),
                        "minimize" => drop(winextra::show_all(&pids, true)),
                        "front" => drop(winextra::show_all(&pids, false)),
                        _ => drop(trim_pids(&pids)),
                    }
                }
            }
            "afk" => {
                if let Some(state) = app.try_state::<Arc<AppState>>() {
                    let st: Arc<AppState> = state.inner().clone();
                    tauri::async_runtime::spawn(async move {
                        run_anti_afk(&st, true).await;
                    });
                }
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, ev| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = ev
            {
                show_main(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if window.label() == "main" {
                    let (to_tray, eco) = window
                        .app_handle()
                        .try_state::<Arc<AppState>>()
                        .map(|s| s.store.read(|d| (d.settings.close_to_tray, d.settings.eco_mode)))
                        .unwrap_or((false, false));
                    // In low-usage mode the window really closes (freeing the
                    // web view's memory) and Umbra keeps running in the tray.
                    if to_tray && !eco {
                        api.prevent_close();
                        let _ = window.hide();
                    }
                }
            }
        })
        .setup(|app| {
            let dir = app.path().app_data_dir().expect("data dir");
            let state = Arc::new(AppState {
                store: Store::load(dir),
                api: Api::new(),
                instances: Mutex::new(Vec::new()),
                claimed: Mutex::new(HashSet::new()),
                rejoins: Mutex::new(HashMap::new()),
                heads: Mutex::new(HashMap::new()),
                multi_warning: Mutex::new(false),
                basic_locked: Mutex::new(None),
                rpc: discord::Rpc::start(),
                main_job: Mutex::new(None),
                client_windows: Mutex::new(HashMap::new()),
                presence: Mutex::new(HashMap::new()),
                logs: Mutex::new(rbxlogs::Logs::default()),
                launch_ids: Mutex::new(HashMap::new()),
                arrange_due: Mutex::new(None),
                island_until: Mutex::new(0),
                launches: AtomicUsize::new(0),
                cancel_launch: AtomicBool::new(false),
                alerts: Mutex::new(Vec::new()),
            });
            // Grab the Roblox singleton early, before any client starts.
            if state.store.read(|d| d.settings.multi_instance) {
                let mut sys = System::new();
                if launch::roblox_pids(&mut sys).is_empty() {
                    let _ = launch::enable_multi_instance();
                }
            }
            start_watcher(app.handle().clone(), state.clone());
            {
                let st = state.clone();
                tauri::async_runtime::spawn(async move {
                    loop {
                        tokio::time::sleep(Duration::from_secs(2)).await;
                        flush_alerts(&st).await;
                    }
                });
            }
            setup_tray(app)?;
            app.manage(state.clone());
            if let Err(err) = setup_island(app.handle(), state) {
                eprintln!("island: {err}");
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            accounts_list,
            account_sign_in,
            account_add_cookie,
            account_remove,
            account_set_alias,
            account_move,
            account_set_main,
            accounts_befriend,
            home_feed,
            private_servers,
            accounts_check,
            friends_online,
            outfits_list,
            outfit_wear,
            avatar_render,
            games_search,
            game_detail,
            game_servers,
            game_icons,
            library,
            favorite_set,
            recent_remove,
            resolve_link,
            launch,
            instances_list,
            instance_kill,
            instances_kill_all,
            instance_set_rejoin,
            instance_set_muted,
            tile_windows,
            clients_show,
            webhook_test,
            island_stats,
            throttle_toggle,
            sets_list,
            set_create,
            set_switch,
            set_rename,
            set_delete,
            launch_cancel,
            island_action,
            presence_list,
            clients_trim,
            anti_afk_now,
            instance_focus,
            server_hop,
            settings_get,
            settings_set,
            status,
        ])
        .build(tauri::generate_context!())
        .expect("error while building Umbra")
        .run(|app, event| {
            // Closing the last window only quits when not living in the tray.
            if let tauri::RunEvent::ExitRequested { api, code: None, .. } = event {
                let to_tray = app
                    .try_state::<Arc<AppState>>()
                    .map(|s| s.store.read(|d| d.settings.close_to_tray))
                    .unwrap_or(false);
                if to_tray {
                    api.prevent_exit();
                }
            }
        });
}
