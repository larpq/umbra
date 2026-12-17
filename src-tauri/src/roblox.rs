//! Thin client for Roblox's public web APIs. Requests that need an account
//! send its cookie only to roblox.com hosts.

use anyhow::{anyhow, bail, Result};
use reqwest::header::{HeaderMap, HeaderValue, CONTENT_TYPE, COOKIE, REFERER, USER_AGENT};
use reqwest::{Client, Method, StatusCode};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

pub struct Api {
    http: Client,
    /// x-csrf-token per cookie, kept in memory only.
    csrf: Mutex<HashMap<String, String>>,
}

#[derive(Serialize, Clone, Debug)]
pub struct AuthedUser {
    pub id: u64,
    pub name: String,
    pub display_name: String,
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct GameCard {
    pub universe_id: u64,
    pub place_id: u64,
    pub name: String,
    pub creator: String,
    pub playing: u64,
    pub likes: u64,
    pub dislikes: u64,
    pub icon: Option<String>,
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct GameDetail {
    pub universe_id: u64,
    pub place_id: u64,
    pub name: String,
    pub description: String,
    pub creator: String,
    pub playing: u64,
    pub visits: u64,
    pub favorites: u64,
    pub max_players: u64,
    pub genre: String,
    pub icon: Option<String>,
    pub banner: Option<String>,
}

#[derive(Serialize, Clone, Debug)]
pub struct Server {
    pub id: String,
    pub playing: u64,
    pub max_players: u64,
    pub ping: Option<f64>,
    pub fps: Option<f64>,
}

#[derive(Serialize, Clone, Debug)]
pub struct ServerPage {
    pub servers: Vec<Server>,
    pub next: Option<String>,
}

#[derive(Serialize, Clone, Debug)]
pub struct Sort {
    pub id: String,
    pub title: String,
    pub games: Vec<GameCard>,
}

#[derive(Serialize, Clone, Debug)]
pub struct PrivateServer {
    pub id: u64,
    pub name: String,
    pub owner: String,
    pub playing: u64,
    pub max_players: u64,
    pub access_code: Option<String>,
}

#[derive(Serialize, Clone, Debug)]
pub struct Outfit {
    pub id: u64,
    pub name: String,
    pub thumb: Option<String>,
}

#[derive(Serialize, Clone, Debug)]
pub struct Friend {
    pub user_id: u64,
    pub name: String,
    pub display_name: String,
    pub headshot: Option<String>,
    /// 0 offline, 1 online (website), 2 in game, 3 in Studio
    pub presence: u64,
    pub location: String,
    pub place_id: Option<u64>,
    pub job_id: Option<String>,
}

fn u(v: &Value, k: &str) -> u64 {
    v.get(k).and_then(|x| x.as_u64()).unwrap_or(0)
}
fn s(v: &Value, k: &str) -> String {
    v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string()
}

impl Api {
    pub fn new() -> Self {
        let http = Client::builder()
            .timeout(Duration::from_secs(20))
            .build()
            .expect("http client");
        Self {
            http,
            csrf: Mutex::new(HashMap::new()),
        }
    }

    fn headers(cookie: Option<&str>) -> HeaderMap {
        let mut h = HeaderMap::new();
        h.insert(USER_AGENT, HeaderValue::from_static(UA));
        h.insert(REFERER, HeaderValue::from_static("https://www.roblox.com/"));
        if let Some(c) = cookie {
            if let Ok(v) = HeaderValue::from_str(&format!(".ROBLOSECURITY={c}")) {
                h.insert(COOKIE, v);
            }
        }
        h
    }

    pub async fn get(&self, url: &str, cookie: Option<&str>) -> Result<Value> {
        let r = self.http.get(url).headers(Self::headers(cookie)).send().await?;
        let st = r.status();
        if st == StatusCode::UNAUTHORIZED {
            bail!("This account's session has expired. Sign in again.");
        }
        if st == StatusCode::TOO_MANY_REQUESTS {
            bail!("Roblox is rate limiting requests. Try again in a moment.");
        }
        if !st.is_success() {
            bail!("Roblox returned {} for {}", st.as_u16(), short(url));
        }
        Ok(r.json().await?)
    }

    /// Authenticated write request with Roblox's CSRF token dance.
    pub async fn send(
        &self,
        method: Method,
        url: &str,
        cookie: &str,
        body: Option<Value>,
    ) -> Result<(Value, HeaderMap)> {
        for attempt in 0..2 {
            let mut h = Self::headers(Some(cookie));
            h.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
            h.insert("Origin", HeaderValue::from_static("https://www.roblox.com"));
            if let Some(t) = self.csrf.lock().unwrap().get(cookie) {
                if let Ok(v) = HeaderValue::from_str(t) {
                    h.insert("x-csrf-token", v);
                }
            }
            let mut req = self.http.request(method.clone(), url).headers(h);
            req = req.body(body.as_ref().map(|b| b.to_string()).unwrap_or_else(|| "{}".into()));
            let r = req.send().await?;
            let st = r.status();
            if st == StatusCode::FORBIDDEN && attempt == 0 {
                if let Some(t) = r.headers().get("x-csrf-token").and_then(|v| v.to_str().ok()) {
                    self.csrf
                        .lock()
                        .unwrap()
                        .insert(cookie.to_string(), t.to_string());
                    continue;
                }
            }
            if st == StatusCode::UNAUTHORIZED {
                bail!("This account's session has expired. Sign in again.");
            }
            if r.headers().contains_key("rblx-challenge-id") {
                bail!("Roblox asked for a verification check. Do this one on roblox.com.");
            }
            let headers = r.headers().clone();
            let text = r.text().await.unwrap_or_default();
            if !st.is_success() {
                bail!("Roblox returned {} for {}", st.as_u16(), short(url));
            }
            let v = serde_json::from_str(&text).unwrap_or(Value::Null);
            return Ok((v, headers));
        }
        Err(anyhow!("Roblox refused the request"))
    }

    // ---- Accounts --------------------------------------------------------

    pub async fn authenticated_user(&self, cookie: &str) -> Result<AuthedUser> {
        let v = self
            .get("https://users.roblox.com/v1/users/authenticated", Some(cookie))
            .await?;
        Ok(AuthedUser {
            id: u(&v, "id"),
            name: s(&v, "name"),
            display_name: s(&v, "displayName"),
        })
    }

    pub async fn auth_ticket(&self, cookie: &str) -> Result<String> {
        let (_, h) = self
            .send(
                Method::POST,
                "https://auth.roblox.com/v1/authentication-ticket",
                cookie,
                None,
            )
            .await?;
        h.get("rbx-authentication-ticket")
            .and_then(|v| v.to_str().ok())
            .map(|s| s.to_string())
            .ok_or_else(|| anyhow!("Roblox did not issue a launch ticket"))
    }

    pub async fn headshots(&self, ids: &[u64]) -> HashMap<u64, String> {
        self.thumbs("users/avatar-headshot?userIds", ids, "150x150").await
    }

    pub async fn avatar_render(&self, id: u64) -> Option<String> {
        self.thumbs("users/avatar?userIds", &[id], "420x420")
            .await
            .remove(&id)
    }

    async fn thumbs(&self, path: &str, ids: &[u64], size: &str) -> HashMap<u64, String> {
        let mut out = HashMap::new();
        for chunk in ids.chunks(100) {
            if chunk.is_empty() {
                continue;
            }
            let list = chunk.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(",");
            let url = format!(
                "https://thumbnails.roblox.com/v1/{path}={list}&size={size}&format=Png&isCircular=false"
            );
            if let Ok(v) = self.get(&url, None).await {
                for d in v["data"].as_array().cloned().unwrap_or_default() {
                    if let Some(img) = d["imageUrl"].as_str() {
                        out.insert(u(&d, "targetId"), img.to_string());
                    }
                }
            }
        }
        out
    }

    // ---- Games -----------------------------------------------------------

    pub async fn search_games(&self, query: &str) -> Result<Vec<GameCard>> {
        let session = format!("{:x}", rand::random::<u128>());
        let url = format!(
            "https://apis.roblox.com/search-api/omni-search?searchQuery={}&sessionId={}&pageType=all",
            urlencoding::encode(query),
            session
        );
        let v = self.get(&url, None).await?;
        let mut games = Vec::new();
        for group in v["searchResults"].as_array().cloned().unwrap_or_default() {
            if group["contentGroupType"].as_str() != Some("Game") {
                continue;
            }
            for c in group["contents"].as_array().cloned().unwrap_or_default() {
                games.push(GameCard {
                    universe_id: u(&c, "universeId"),
                    place_id: u(&c, "rootPlaceId"),
                    name: s(&c, "name"),
                    creator: s(&c, "creatorName"),
                    playing: u(&c, "playerCount"),
                    likes: u(&c, "totalUpVotes"),
                    dislikes: u(&c, "totalDownVotes"),
                    icon: None,
                });
            }
        }
        let ids: Vec<u64> = games.iter().map(|g| g.universe_id).collect();
        let icons = self.game_icons(&ids).await;
        for g in &mut games {
            g.icon = icons.get(&g.universe_id).cloned();
        }
        Ok(games)
    }

    pub async fn game_icons(&self, universe_ids: &[u64]) -> HashMap<u64, String> {
        self.thumbs("games/icons?universeIds", universe_ids, "256x256")
            .await
    }

    pub async fn universe_of_place(&self, place_id: u64) -> Result<u64> {
        let v = self
            .get(
                &format!("https://apis.roblox.com/universes/v1/places/{place_id}/universe"),
                None,
            )
            .await?;
        let id = u(&v, "universeId");
        if id == 0 {
            bail!("That place doesn't exist");
        }
        Ok(id)
    }

    pub async fn game_detail(&self, place_id: u64) -> Result<GameDetail> {
        let uid = self.universe_of_place(place_id).await?;
        let v = self
            .get(
                &format!("https://games.roblox.com/v1/games?universeIds={uid}"),
                None,
            )
            .await?;
        let d = v["data"]
            .get(0)
            .cloned()
            .ok_or_else(|| anyhow!("Game not found"))?;
        let mut g = GameDetail {
            universe_id: uid,
            place_id: if u(&d, "rootPlaceId") > 0 { u(&d, "rootPlaceId") } else { place_id },
            name: s(&d, "name"),
            description: s(&d, "description"),
            creator: d["creator"]["name"].as_str().unwrap_or("").to_string(),
            playing: u(&d, "playing"),
            visits: u(&d, "visits"),
            favorites: u(&d, "favoritedCount"),
            max_players: u(&d, "maxPlayers"),
            genre: s(&d, "genre"),
            icon: None,
            banner: None,
        };
        g.icon = self.game_icons(&[uid]).await.remove(&uid);
        let banner_url = format!(
            "https://thumbnails.roblox.com/v1/games/multiget/thumbnails?universeIds={uid}&countPerUniverse=1&defaults=true&size=768x432&format=Png&isCircular=false"
        );
        if let Ok(b) = self.get(&banner_url, None).await {
            g.banner = b["data"][0]["thumbnails"][0]["imageUrl"]
                .as_str()
                .map(|s| s.to_string());
        }
        Ok(g)
    }

    pub async fn servers(&self, place_id: u64, cursor: Option<String>) -> Result<ServerPage> {
        self.servers_sorted(place_id, cursor, false).await
    }

    /// Public servers, emptiest first when `asc`.
    pub async fn servers_sorted(&self, place_id: u64, cursor: Option<String>, asc: bool) -> Result<ServerPage> {
        let order = if asc { "Asc" } else { "Desc" };
        let mut url = format!(
            "https://games.roblox.com/v1/games/{place_id}/servers/Public?sortOrder={order}&excludeFullGames=true&limit=100"
        );
        if let Some(c) = cursor {
            url.push_str(&format!("&cursor={}", urlencoding::encode(&c)));
        }
        let v = self.get(&url, None).await?;
        let servers = v["data"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|d| Server {
                id: s(d, "id"),
                playing: u(d, "playing"),
                max_players: u(d, "maxPlayers"),
                ping: d["ping"].as_f64(),
                fps: d["fps"].as_f64(),
            })
            .collect();
        Ok(ServerPage {
            servers,
            next: v["nextPageCursor"].as_str().map(|s| s.to_string()),
        })
    }

    // ---- Friends ---------------------------------------------------------

    pub async fn friends_online(&self, user_id: u64, cookie: &str) -> Result<Vec<Friend>> {
        let v = self
            .get(
                &format!("https://friends.roblox.com/v1/users/{user_id}/friends"),
                Some(cookie),
            )
            .await?;
        let ids: Vec<u64> = v["data"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|d| u(d, "id"))
            .filter(|i| *i > 0)
            .collect();

        let mut online = Vec::new();
        for chunk in ids.chunks(100) {
            let (p, _) = self
                .send(
                    Method::POST,
                    "https://presence.roblox.com/v1/presence/users",
                    cookie,
                    Some(json!({ "userIds": chunk })),
                )
                .await?;
            for d in p["userPresences"].as_array().cloned().unwrap_or_default() {
                let kind = u(&d, "userPresenceType");
                if kind == 0 {
                    continue;
                }
                online.push(Friend {
                    user_id: u(&d, "userId"),
                    name: String::new(),
                    display_name: String::new(),
                    headshot: None,
                    presence: kind,
                    location: s(&d, "lastLocation"),
                    place_id: d["placeId"].as_u64(),
                    job_id: d["gameId"].as_str().map(|s| s.to_string()),
                });
            }
        }

        // The friends endpoint no longer always includes names, so look them up.
        let ids: Vec<u64> = online.iter().map(|f| f.user_id).collect();
        let mut names: HashMap<u64, (String, String)> = HashMap::new();
        for chunk in ids.chunks(100) {
            if let Ok((r, _)) = self
                .send(
                    Method::POST,
                    "https://users.roblox.com/v1/users",
                    cookie,
                    Some(json!({ "userIds": chunk, "excludeBannedUsers": true })),
                )
                .await
            {
                for d in r["data"].as_array().cloned().unwrap_or_default() {
                    names.insert(u(&d, "id"), (s(&d, "name"), s(&d, "displayName")));
                }
            }
        }
        let heads = self.headshots(&ids).await;
        for f in &mut online {
            if let Some((n, dn)) = names.get(&f.user_id) {
                f.name = n.clone();
                f.display_name = dn.clone();
            }
            f.headshot = heads.get(&f.user_id).cloned();
        }
        online.sort_by(|a, b| b.presence.cmp(&a.presence).then(a.name.cmp(&b.name)));
        Ok(online)
    }

    // ---- Home feed -------------------------------------------------------

    /// Roblox's home page rows (Top Trending, Top Playing Now, ...). With a
    /// cookie, Roblox also includes that account's personal rows such as
    /// recently played.
    pub async fn sorts(&self, cookie: Option<&str>) -> Result<Vec<Sort>> {
        let session = format!("{:x}", rand::random::<u128>());
        let url = format!(
            "https://apis.roblox.com/explore-api/v1/get-sorts?sessionId={session}&device=computer&country=all"
        );
        let v = self.get(&url, cookie).await?;
        let mut sorts = Vec::new();
        for so in v["sorts"].as_array().cloned().unwrap_or_default() {
            if so["contentType"].as_str() != Some("Games") {
                continue;
            }
            let games: Vec<GameCard> = so["games"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .filter(|g| !g["isSponsored"].as_bool().unwrap_or(false))
                .map(|c| GameCard {
                    universe_id: u(c, "universeId"),
                    place_id: u(c, "rootPlaceId"),
                    name: s(c, "name"),
                    creator: String::new(),
                    playing: u(c, "playerCount"),
                    likes: u(c, "totalUpVotes"),
                    dislikes: u(c, "totalDownVotes"),
                    icon: None,
                })
                .filter(|g| g.place_id > 0)
                .collect();
            if games.is_empty() {
                continue;
            }
            sorts.push(Sort {
                id: s(&so, "sortId"),
                title: s(&so, "sortDisplayName"),
                games,
            });
        }
        let ids: Vec<u64> = sorts
            .iter()
            .flat_map(|s| s.games.iter().map(|g| g.universe_id))
            .collect::<std::collections::HashSet<_>>()
            .into_iter()
            .collect();
        let icons = self.game_icons(&ids).await;
        for so in &mut sorts {
            for g in &mut so.games {
                g.icon = icons.get(&g.universe_id).cloned();
            }
        }
        Ok(sorts)
    }

    // ---- Private servers -------------------------------------------------

    pub async fn private_servers(&self, place_id: u64, cookie: &str) -> Result<Vec<PrivateServer>> {
        let mut out = Vec::new();
        let mut cursor = String::new();
        for _ in 0..5 {
            let url = format!(
                "https://games.roblox.com/v1/games/{place_id}/private-servers?limit=100&sortOrder=Desc&cursor={}",
                urlencoding::encode(&cursor)
            );
            let v = self.get(&url, Some(cookie)).await?;
            for d in v["data"].as_array().cloned().unwrap_or_default() {
                out.push(PrivateServer {
                    id: u(&d, "vipServerId"),
                    name: s(&d, "name"),
                    owner: d["owner"]["displayName"]
                        .as_str()
                        .or_else(|| d["owner"]["name"].as_str())
                        .unwrap_or("")
                        .to_string(),
                    playing: u(&d, "playing"),
                    max_players: u(&d, "maxPlayers"),
                    access_code: d["accessCode"].as_str().map(|s| s.to_string()),
                });
            }
            match v["nextPageCursor"].as_str() {
                Some(c) if !c.is_empty() => cursor = c.to_string(),
                _ => break,
            }
        }
        Ok(out)
    }

    // ---- Presence and friendships between own accounts -------------------

    /// Where a user is playing right now: (place id, server id).
    pub async fn in_game(&self, user_id: u64, cookie: &str) -> Option<(u64, String)> {
        let (v, _) = self
            .send(
                Method::POST,
                "https://presence.roblox.com/v1/presence/users",
                cookie,
                Some(json!({ "userIds": [user_id] })),
            )
            .await
            .ok()?;
        let p = v["userPresences"].get(0)?;
        if u(p, "userPresenceType") != 2 {
            return None;
        }
        let place = p["placeId"].as_u64()?;
        let job = p["gameId"].as_str()?.to_string();
        Some((place, job))
    }

    /// Posts a message to a Discord webhook (only Discord's own webhook URLs).
    pub async fn post_webhook(&self, url: &str, body: &Value) -> Result<()> {
        let ok = ["https://discord.com/api/webhooks/", "https://discordapp.com/api/webhooks/", "https://ptb.discord.com/api/webhooks/", "https://canary.discord.com/api/webhooks/"]
            .iter()
            .any(|p| url.starts_with(p));
        if !ok {
            bail!("That isn't a Discord webhook link");
        }
        let r = self.http.post(url).json(body).send().await?;
        if !r.status().is_success() {
            bail!("Discord answered {}", r.status());
        }
        Ok(())
    }

    /// Presence for up to 100 users, as seen by the account whose cookie is
    /// used. Server details only show for that account itself and its
    /// friends (when their privacy allows).
    pub async fn presences(&self, ids: &[u64], cookie: &str) -> Result<HashMap<u64, Presence>> {
        let (v, _) = self
            .send(
                Method::POST,
                "https://presence.roblox.com/v1/presence/users",
                cookie,
                Some(json!({ "userIds": ids })),
            )
            .await?;
        Ok(v["userPresences"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|p| {
                (
                    u(p, "userId"),
                    Presence {
                        kind: match u(p, "userPresenceType") {
                            1 => "online",
                            2 => "in_game",
                            3 => "studio",
                            4 => "invisible",
                            _ => "offline",
                        }
                        .into(),
                        place_id: p["placeId"].as_u64(),
                        universe_id: p["universeId"].as_u64(),
                        job_id: p["gameId"].as_str().map(|s| s.to_string()),
                        location: s(p, "lastLocation"),
                    },
                )
            })
            .collect())
    }

    /// "Friends", "NotFriends", "RequestSent" or "RequestReceived" for each id.
    pub async fn friend_statuses(&self, user_id: u64, others: &[u64], cookie: &str) -> Result<HashMap<u64, String>> {
        let list = others.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(",");
        let v = self
            .get(
                &format!("https://friends.roblox.com/v1/users/{user_id}/friends/statuses?userIds={list}"),
                Some(cookie),
            )
            .await?;
        Ok(v["data"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|d| (u(d, "id"), s(d, "status")))
            .collect())
    }

    pub async fn send_friend_request(&self, to: u64, cookie: &str) -> Result<()> {
        self.send(
            Method::POST,
            &format!("https://friends.roblox.com/v1/users/{to}/request-friendship"),
            cookie,
            Some(json!({ "friendshipOriginSourceType": "PlayerSearch" })),
        )
        .await
        .map(|_| ())
    }

    pub async fn accept_friend_request(&self, from: u64, cookie: &str) -> Result<()> {
        self.send(
            Method::POST,
            &format!("https://friends.roblox.com/v1/users/{from}/accept-friend-request"),
            cookie,
            None,
        )
        .await
        .map(|_| ())
    }

    // ---- Avatar ----------------------------------------------------------

    pub async fn outfits(&self, user_id: u64, cookie: &str) -> Result<Vec<Outfit>> {
        let mut outfits = Vec::new();
        let mut token = String::new();
        for _ in 0..10 {
            let url = format!(
                "https://avatar.roblox.com/v2/avatar/users/{user_id}/outfits?outfitType=Avatar&page=1&itemsPerPage=50&isEditable=true&paginationToken={}",
                urlencoding::encode(&token)
            );
            let v = self.get(&url, Some(cookie)).await?;
            for d in v["data"].as_array().cloned().unwrap_or_default() {
                outfits.push(Outfit {
                    id: u(&d, "id"),
                    name: s(&d, "name"),
                    thumb: None,
                });
            }
            match v["paginationToken"].as_str() {
                Some(t) if !t.is_empty() => token = t.to_string(),
                _ => break,
            }
        }
        let ids: Vec<u64> = outfits.iter().map(|o| o.id).collect();
        let thumbs = self
            .thumbs("users/outfits?userOutfitIds", &ids, "150x150")
            .await;
        for o in &mut outfits {
            o.thumb = thumbs.get(&o.id).cloned();
        }
        Ok(outfits)
    }

    /// Put on a saved outfit. Tries the one-call endpoint first, then applies
    /// the outfit's parts one by one.
    pub async fn wear_outfit(&self, outfit_id: u64, cookie: &str) -> Result<()> {
        if self
            .send(
                Method::POST,
                &format!("https://avatar.roblox.com/v1/outfits/{outfit_id}/wear"),
                cookie,
                None,
            )
            .await
            .is_ok()
        {
            return Ok(());
        }

        let mut d = Value::Null;
        for url in [
            format!("https://avatar.roblox.com/v1/outfits/{outfit_id}/details"),
            format!("https://avatar.roblox.com/v3/outfits/{outfit_id}/details"),
        ] {
            if let Ok(v) = self.get(&url, Some(cookie)).await {
                d = v;
                break;
            }
        }
        if d.is_null() {
            bail!("Couldn't read that outfit");
        }

        let assets: Vec<Value> = d["assets"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|a| {
                let mut o = json!({ "id": u(a, "id") });
                if let Some(m) = a.get("meta") {
                    o["meta"] = m.clone();
                }
                o
            })
            .collect();
        self.send(
            Method::POST,
            "https://avatar.roblox.com/v2/avatar/set-wearing-assets",
            cookie,
            Some(json!({ "assets": assets })),
        )
        .await?;

        let bc = &d["bodyColors"];
        if bc.get("headColorId").is_some() {
            let _ = self
                .send(Method::POST, "https://avatar.roblox.com/v1/avatar/set-body-colors", cookie, Some(bc.clone()))
                .await;
        } else if bc.get("headColor3").is_some() {
            let _ = self
                .send(Method::POST, "https://avatar.roblox.com/v2/avatar/set-body-colors", cookie, Some(bc.clone()))
                .await;
        }
        if let Some(t) = d["playerAvatarType"].as_str() {
            let _ = self
                .send(
                    Method::POST,
                    "https://avatar.roblox.com/v1/avatar/set-player-avatar-type",
                    cookie,
                    Some(json!({ "playerAvatarType": t })),
                )
                .await;
        }
        if d["scale"].is_object() {
            let _ = self
                .send(Method::POST, "https://avatar.roblox.com/v1/avatar/set-scales", cookie, Some(d["scale"].clone()))
                .await;
        }
        Ok(())
    }
}

fn short(url: &str) -> String {
    url.split('?').next().unwrap_or(url).to_string()
}

#[derive(Serialize, Clone, Debug, Default, PartialEq)]
pub struct Presence {
    /// "offline" | "online" | "in_game" | "studio" | "invisible"
    pub kind: String,
    pub place_id: Option<u64>,
    pub universe_id: Option<u64>,
    pub job_id: Option<String>,
    pub location: String,
}
