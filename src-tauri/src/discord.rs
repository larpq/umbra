//! Discord Rich Presence: shows the game you're playing on your Discord
//! profile. Talks to the local Discord app over its named pipe only.

use discord_rich_presence::activity::{Activity, ActivityType, Assets, Button, StatusDisplayType, Timestamps};
use discord_rich_presence::{DiscordIpc, DiscordIpcClient};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::time::Duration;

#[derive(Clone, PartialEq, Debug)]
pub struct Presence {
    pub app_id: String,
    pub game: String,
    pub state: String,
    pub icon: Option<String>,
    pub place_id: Option<u64>,
    pub job_id: Option<String>,
    pub started_ms: i64,
    pub join_button: bool,
}

pub struct Rpc {
    tx: Sender<Option<Presence>>,
    last: std::sync::Mutex<Option<Presence>>,
}

impl Rpc {
    pub fn start() -> Self {
        let (tx, rx) = channel();
        std::thread::spawn(move || worker(rx));
        Self {
            tx,
            last: std::sync::Mutex::new(None),
        }
    }

    /// Sends only when something changed.
    pub fn set(&self, p: Option<Presence>) {
        let mut last = self.last.lock().unwrap();
        if *last != p {
            *last = p.clone();
            let _ = self.tx.send(p);
        }
    }
}

fn worker(rx: Receiver<Option<Presence>>) {
    let mut client: Option<(String, DiscordIpcClient)> = None;
    let mut want: Option<Presence> = None;
    let mut dirty = false;
    loop {
        match rx.recv_timeout(Duration::from_secs(15)) {
            Ok(p) => {
                want = p;
                dirty = true;
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        // Retry periodically, e.g. when Discord was opened after Umbra.
        if !dirty && !(want.is_some() && client.is_none()) {
            continue;
        }
        match &want {
            None => {
                if let Some((_, mut c)) = client.take() {
                    let _ = c.clear_activity();
                    let _ = c.close();
                }
                dirty = false;
            }
            Some(p) => {
                if client.as_ref().map(|(id, _)| id != &p.app_id).unwrap_or(true) {
                    if let Some((_, mut c)) = client.take() {
                        let _ = c.close();
                    }
                    let mut c = DiscordIpcClient::new(&p.app_id);
                    if c.connect().is_err() {
                        continue; // Discord isn't running; try again later
                    }
                    client = Some((p.app_id.clone(), c));
                }
                let (_, c) = client.as_mut().unwrap();
                if c.set_activity(build(p)).is_ok() {
                    dirty = false;
                } else {
                    let _ = c.close();
                    client = None;
                }
            }
        }
    }
}

fn build(p: &Presence) -> Activity<'_> {
    let mut assets = Assets::new().large_text(p.game.as_str());
    if let Some(icon) = &p.icon {
        assets = assets.large_image(icon.as_str());
    }
    let mut a = Activity::new()
        .activity_type(ActivityType::Playing)
        .status_display_type(StatusDisplayType::Details)
        .details(p.game.as_str())
        .state(p.state.as_str())
        .assets(assets)
        .timestamps(Timestamps::new().start(p.started_ms));
    let mut buttons = Vec::new();
    if let Some(place) = p.place_id {
        if p.join_button {
            if let Some(job) = &p.job_id {
                buttons.push(Button::new(
                    "Join server",
                    format!("https://www.roblox.com/games/start?placeId={place}&gameInstanceId={job}"),
                ));
            }
        }
        buttons.push(Button::new("View game", format!("https://www.roblox.com/games/{place}")));
    }
    if !buttons.is_empty() {
        a = a.buttons(buttons);
    }
    a
}
