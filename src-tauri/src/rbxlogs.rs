//! Reads the Roblox client's own log files to tell, per account, whether a
//! client is really in a server. This works for every account regardless of
//! friends or privacy settings, unlike Roblox's presence API.

use regex::Regex;
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    /// Started joining a server.
    Joining { place_id: u64, job_id: String },
    InServer { place_id: u64, job_id: String },
    /// Left or lost the server.
    Left,
}

#[derive(Default)]
struct FileState {
    offset: u64,
    created: u64,
    user_id: Option<u64>,
    state: Option<State>,
    /// Error code from the last disconnect, if the log gave one.
    reason: Option<u32>,
    partial: String,
}

#[derive(Default)]
pub struct Logs {
    files: HashMap<PathBuf, FileState>,
}

fn res() -> &'static [Regex; 3] {
    static R: OnceLock<[Regex; 3]> = OnceLock::new();
    R.get_or_init(|| {
        [
            Regex::new(r"! Joining game '([0-9a-fA-F-]{36})' place (\d+)").unwrap(),
            Regex::new(r"userid:(\d+)").unwrap(),
            Regex::new(r"(?i)disconnect\w*[^0-9]{0,40}?reason\D{0,12}(\d{3})").unwrap(),
        ]
    })
}

/// Roblox's disconnect error codes, in words.
pub fn reason_text(code: Option<u32>) -> String {
    match code {
        Some(267) => "kicked by the game (267)".into(),
        Some(273) => "same account joined from somewhere else (273)".into(),
        Some(277) => "lost connection (277)".into(),
        Some(279) => "couldn't connect (279)".into(),
        Some(268) => "kicked for unexpected client behaviour (268)".into(),
        Some(266) => "server timed out (266)".into(),
        Some(264) => "same account launched again (264)".into(),
        Some(c) => format!("disconnected (error {c})"),
        None => "disconnected".into(),
    }
}

fn logs_dir() -> Option<PathBuf> {
    dirs::data_local_dir().map(|d| d.join("Roblox").join("logs"))
}

fn secs(t: SystemTime) -> u64 {
    t.duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

impl Logs {
    /// Reads whatever was added to recent player logs since the last call.
    pub fn refresh(&mut self) {
        let Some(dir) = logs_dir() else { return };
        let Ok(rd) = std::fs::read_dir(&dir) else { return };
        let cutoff = SystemTime::now() - Duration::from_secs(12 * 3600);
        let mut seen = Vec::new();
        for ent in rd.flatten() {
            let p = ent.path();
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if !name.contains("Player") || !name.ends_with(".log") {
                continue;
            }
            let Ok(meta) = ent.metadata() else { continue };
            let modified = meta.modified().unwrap_or(UNIX_EPOCH);
            if modified < cutoff {
                continue;
            }
            seen.push(p.clone());
            let created = secs(meta.created().unwrap_or(modified));
            let fs = self.files.entry(p.clone()).or_insert_with(|| FileState { created, ..Default::default() });
            if meta.len() <= fs.offset {
                continue;
            }
            let Ok(mut f) = File::open(&p) else { continue };
            if f.seek(SeekFrom::Start(fs.offset)).is_err() {
                continue;
            }
            let mut buf = Vec::new();
            if f.take(8 * 1024 * 1024).read_to_end(&mut buf).is_err() {
                continue;
            }
            fs.offset += buf.len() as u64;
            let text = format!("{}{}", std::mem::take(&mut fs.partial), String::from_utf8_lossy(&buf));
            let (whole, rest) = match text.rfind('\n') {
                Some(i) => (&text[..=i], text[i + 1..].to_string()),
                None => ("", text.clone()),
            };
            fs.partial = rest;
            for line in whole.lines() {
                parse_line(fs, line);
            }
        }
        self.files.retain(|p, _| seen.contains(p));
    }

    /// The last disconnect reason in this account's newest log.
    pub fn reason_for(&self, user_id: u64, since: u64) -> Option<u32> {
        self.files
            .values()
            .filter(|f| f.user_id == Some(user_id) && f.created + 60 >= since)
            .max_by_key(|f| f.created)
            .and_then(|f| f.reason)
    }

    /// The newest log for this account created after `since` (unix secs).
    pub fn state_for(&self, user_id: u64, since: u64) -> Option<State> {
        self.files
            .values()
            .filter(|f| f.user_id == Some(user_id) && f.created + 60 >= since)
            .max_by_key(|f| f.created)
            .and_then(|f| f.state.clone())
    }
}

fn parse_line(fs: &mut FileState, line: &str) {
    let [join, uid, why] = res();
    if let Some(c) = why.captures(line) {
        fs.reason = c[1].parse().ok();
    }
    if let Some(c) = join.captures(line) {
        fs.state = Some(State::Joining { job_id: c[1].to_string(), place_id: c[2].parse().unwrap_or(0) });
        fs.reason = None;
    } else if line.contains("game_join_loadtime") {
        if let Some(c) = uid.captures(line) {
            fs.user_id = c[1].parse().ok();
        }
        if let Some(State::Joining { place_id, job_id }) = fs.state.clone() {
            fs.state = Some(State::InServer { place_id, job_id });
        }
    } else if line.contains("[FLog::Network] serverId:") || line.contains("[FLog::Network] Replicator created") {
        if let Some(State::Joining { place_id, job_id }) = fs.state.clone() {
            fs.state = Some(State::InServer { place_id, job_id });
        }
    } else if line.contains("Time to disconnect replication data")
        || line.contains("leaveUGCGameInternal")

    {
        fs.state = Some(State::Left);
    }
}
