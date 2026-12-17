//! Starting Roblox and keeping track of running clients.
//!
//! Multi-instance works the way other account managers do it: Umbra holds the
//! named singleton object that Roblox checks at startup, so each new client
//! thinks it's the first one. The Roblox client itself is never modified.

use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use sysinfo::{Pid, ProcessesToUpdate, System};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Target {
    Game { place_id: u64 },
    Server { place_id: u64, job_id: String },
    Follow { user_id: u64 },
    Private { place_id: u64, link_code: String },
    /// A private server the account owns or belongs to.
    PrivateAccess { place_id: u64, access_code: String },
}

impl Target {
    pub fn is_private(&self) -> bool {
        matches!(self, Target::Private { .. } | Target::PrivateAccess { .. })
    }

    pub fn place_id(&self) -> Option<u64> {
        match self {
            Target::Game { place_id }
            | Target::Server { place_id, .. }
            | Target::Private { place_id, .. }
            | Target::PrivateAccess { place_id, .. } => Some(*place_id),
            Target::Follow { .. } => None,
        }
    }
}

/// A random browser tracker id. Roblox passes it on the client's command
/// line, so it tells which process belongs to which launch.
pub fn new_tracker_id() -> u64 {
    rand::random::<u64>() % 900_000_000_000 + 100_000_000_000
}

/// The process's command line as one string (empty if unreadable).
pub fn cmdline(sys: &mut System, pid: u32) -> String {
    let p = Pid::from_u32(pid);
    sys.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[p]),
        false,
        sysinfo::ProcessRefreshKind::nothing().with_cmd(sysinfo::UpdateKind::OnlyIfNotSet),
    );
    sys.process(p)
        .map(|pr| pr.cmd().iter().map(|a| a.to_string_lossy()).collect::<Vec<_>>().join(" "))
        .unwrap_or_default()
}

pub fn launch_uri(ticket: &str, target: &Target, btid: u64) -> String {
    let attempt = format!("{:032x}", rand::random::<u128>());
    let q = match target {
        Target::Game { place_id } => format!(
            "request=RequestGame&browserTrackerId={btid}&placeId={place_id}&isPlayTogetherGame=false&joinAttemptId={attempt}&joinAttemptOrigin=PlayButton"
        ),
        Target::Server { place_id, job_id } => format!(
            "request=RequestGameJob&browserTrackerId={btid}&placeId={place_id}&gameId={job_id}&isPlayTogetherGame=false&joinAttemptId={attempt}&joinAttemptOrigin=publicServerListJoin"
        ),
        Target::Follow { user_id } => format!(
            "request=RequestFollowUser&browserTrackerId={btid}&userId={user_id}&joinAttemptId={attempt}&joinAttemptOrigin=followUser"
        ),
        Target::Private { place_id, link_code } => format!(
            "request=RequestPrivateGame&browserTrackerId={btid}&placeId={place_id}&linkCode={link_code}&joinAttemptId={attempt}&joinAttemptOrigin=privateServerListJoin"
        ),
        Target::PrivateAccess { place_id, access_code } => format!(
            "request=RequestPrivateGame&browserTrackerId={btid}&placeId={place_id}&accessCode={access_code}&joinAttemptId={attempt}&joinAttemptOrigin=privateServerListJoin"
        ),
    };
    let launcher = format!("https://www.roblox.com/Game/PlaceLauncher.ashx?{q}");
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    format!(
        "roblox-player:1+launchmode:play+gameinfo:{ticket}+launchtime:{ms}+placelauncherurl:{}+browsertrackerid:{btid}+robloxLocale:en_us+gameLocale:en_us+channel:+LaunchExp:InApp",
        urlencoding::encode(&launcher)
    )
}

pub const PLAYER_EXE: &str = "RobloxPlayerBeta.exe";

/// PIDs of every running Roblox client.
pub fn roblox_pids(sys: &mut System) -> HashSet<u32> {
    sys.refresh_processes(ProcessesToUpdate::All, true);
    sys.processes()
        .iter()
        .filter(|(_, p)| p.name().eq_ignore_ascii_case(PLAYER_EXE))
        .map(|(pid, _)| pid.as_u32())
        .collect()
}

pub fn kill(pid: u32) -> bool {
    let mut sys = System::new();
    sys.refresh_processes(ProcessesToUpdate::Some(&[Pid::from_u32(pid)]), true);
    sys.process(Pid::from_u32(pid)).map(|p| p.kill()).unwrap_or(false)
}

#[cfg(windows)]
mod win_imports {
    pub use windows_sys::Win32::Foundation::CloseHandle;
    pub use windows_sys::Win32::System::ProcessStatus::K32EmptyWorkingSet;
    pub use windows_sys::Win32::System::Threading::{
        OpenProcess, ProcessPowerThrottling, SetProcessInformation,
        PROCESS_POWER_THROTTLING_EXECUTION_SPEED, PROCESS_POWER_THROTTLING_STATE,
        PROCESS_QUERY_INFORMATION, PROCESS_SET_INFORMATION, PROCESS_SET_QUOTA,
    };
}

#[cfg(windows)]
mod win {
    use super::*;
    use std::os::windows::process::CommandExt;
    use std::sync::Mutex;
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE};
    use windows_sys::Win32::System::Threading::{
        CreateMutexW, OpenProcess, SetPriorityClass, ABOVE_NORMAL_PRIORITY_CLASS,
        BELOW_NORMAL_PRIORITY_CLASS, HIGH_PRIORITY_CLASS, NORMAL_PRIORITY_CLASS,
        PROCESS_SET_INFORMATION,
    };
    use winreg::enums::{HKEY_CLASSES_ROOT, HKEY_CURRENT_USER};
    use winreg::RegKey;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    /// Roblox checks this mutex at startup. Holding it first lets more
    /// clients start. (Same approach as Bloxstrap/Fishstrap's watcher.)
    const SINGLETON_MUTEX: &str = "ROBLOX_singletonMutex";
    /// Older multi-instance tools also hold this name. Best effort only:
    /// newer clients create it as an event, so it may already exist with
    /// another type, which is fine.
    const SINGLETON_EXTRA: &str = "ROBLOX_singletonEvent";

    static HELD: Mutex<Vec<usize>> = Mutex::new(Vec::new());

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub enum Lock {
        /// We own the lock: any number of clients can start.
        Owned,
        /// Another tool (e.g. a bootstrapper's watcher) or an open Roblox
        /// client already holds it.
        HeldElsewhere,
    }

    fn create(name: &str) -> (Option<HANDLE>, bool) {
        let w = wide(name);
        let h: HANDLE = unsafe { CreateMutexW(std::ptr::null(), 1, w.as_ptr()) };
        let existed = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        if h.is_null() {
            // The name exists as a different kind of object.
            (None, true)
        } else {
            (Some(h), existed)
        }
    }

    pub fn enable_multi_instance() -> Result<Lock> {
        let mut held = HELD.lock().unwrap();
        if !held.is_empty() {
            return Ok(Lock::Owned);
        }
        let (main, existed) = create(SINGLETON_MUTEX);
        let Some(main) = main else {
            return Ok(Lock::HeldElsewhere);
        };
        if existed {
            // Someone else owns it; our handle would only keep it alive.
            unsafe { CloseHandle(main) };
            return Ok(Lock::HeldElsewhere);
        }
        held.push(main as usize);
        match create(SINGLETON_EXTRA) {
            (Some(extra), false) => held.push(extra as usize),
            (Some(extra), true) => unsafe {
                CloseHandle(extra);
            },
            (None, _) => {}
        }
        Ok(Lock::Owned)
    }

    pub fn disable_multi_instance() {
        let mut held = HELD.lock().unwrap();
        for h in held.drain(..) {
            unsafe { CloseHandle(h as HANDLE) };
        }
    }

    pub fn multi_instance_active() -> bool {
        !HELD.lock().unwrap().is_empty()
    }

    fn handler_command() -> Option<String> {
        let paths = [
            (HKEY_CURRENT_USER, r"Software\Classes\roblox-player\shell\open\command"),
            (HKEY_CLASSES_ROOT, r"roblox-player\shell\open\command"),
        ];
        for (root, path) in paths {
            if let Ok(k) = RegKey::predef(root).open_subkey(path) {
                if let Ok(v) = k.get_value::<String, _>("") {
                    if !v.trim().is_empty() {
                        return Some(v);
                    }
                }
            }
        }
        None
    }

    /// Start the client through whatever handles roblox-player:// links
    /// (the Roblox player, or a bootstrapper such as Bloxstrap).
    pub fn spawn(uri: &str) -> Result<()> {
        let cmd = handler_command().ok_or_else(|| {
            anyhow!("Roblox isn't installed. Install it from roblox.com/download, then try again.")
        })?;
        let cmd = cmd.trim();
        let (exe, rest) = if let Some(stripped) = cmd.strip_prefix('"') {
            let end = stripped.find('"').unwrap_or(stripped.len());
            (&stripped[..end], stripped.get(end + 1..).unwrap_or(""))
        } else {
            match cmd.find(' ') {
                Some(i) => (&cmd[..i], &cmd[i..]),
                None => (cmd, ""),
            }
        };
        let args = if rest.contains("%1") {
            rest.replace("%1", uri)
        } else {
            format!("{rest} {uri}")
        };
        std::process::Command::new(exe)
            .raw_arg(args.trim())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| anyhow!("Couldn't start Roblox: {e}"))?;
        Ok(())
    }

    pub fn set_priority(pid: u32, level: &str) {
        let class = match level {
            "below_normal" => BELOW_NORMAL_PRIORITY_CLASS,
            "above_normal" => ABOVE_NORMAL_PRIORITY_CLASS,
            "high" => HIGH_PRIORITY_CLASS,
            _ => NORMAL_PRIORITY_CLASS,
        };
        unsafe {
            let h = OpenProcess(PROCESS_SET_INFORMATION, 0, pid);
            if !h.is_null() {
                SetPriorityClass(h, class);
                CloseHandle(h);
            }
        }
    }
}

#[cfg(windows)]
mod power {
    use super::win_imports::*;

    /// Windows "efficiency mode" (EcoQoS), as in Task Manager.
    pub fn efficiency_mode(pid: u32) {
        unsafe {
            let h = OpenProcess(PROCESS_SET_INFORMATION, 0, pid);
            if h.is_null() {
                return;
            }
            let state = PROCESS_POWER_THROTTLING_STATE {
                Version: 1,
                ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
                StateMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
            };
            SetProcessInformation(
                h,
                ProcessPowerThrottling,
                &state as *const _ as *const core::ffi::c_void,
                std::mem::size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
            );
            CloseHandle(h);
        }
    }

    /// Asks Windows to page out memory the client isn't actively using.
    pub fn trim_memory(pid: u32) {
        unsafe {
            let h = OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_SET_QUOTA, 0, pid);
            if h.is_null() {
                return;
            }
            K32EmptyWorkingSet(h);
            CloseHandle(h);
        }
    }
}

#[cfg(not(windows))]
mod power {
    pub fn efficiency_mode(_pid: u32) {}
    pub fn trim_memory(_pid: u32) {}
}

pub use power::{efficiency_mode, trim_memory};

#[cfg(windows)]
mod windows_ui {
    use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM};
    use windows_sys::Win32::System::SystemInformation::GetTickCount;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetForegroundWindow, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
        SetForegroundWindow, ShowWindow, SW_RESTORE,
    };

    /// Process that owns the window the user is looking at.
    pub fn foreground_pid() -> Option<u32> {
        unsafe {
            let h = GetForegroundWindow();
            if h.is_null() {
                return None;
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(h, &mut pid);
            Some(pid)
        }
    }

    /// Milliseconds since the last keyboard or mouse input anywhere.
    pub fn idle_ms() -> u64 {
        unsafe {
            let mut info = LASTINPUTINFO {
                cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
                dwTime: 0,
            };
            if GetLastInputInfo(&mut info) == 0 {
                return 0;
            }
            GetTickCount().wrapping_sub(info.dwTime) as u64
        }
    }

    struct Find {
        pid: u32,
        hwnd: HWND,
    }

    unsafe extern "system" fn each(hwnd: HWND, lp: LPARAM) -> BOOL {
        let f = &mut *(lp as *mut Find);
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == f.pid && IsWindowVisible(hwnd) != 0 {
            f.hwnd = hwnd;
            return 0;
        }
        1
    }

    /// Brings a client's window to the front.
    pub fn focus(pid: u32) -> bool {
        unsafe {
            let mut f = Find { pid, hwnd: std::ptr::null_mut() };
            EnumWindows(Some(each), &mut f as *mut Find as LPARAM);
            if f.hwnd.is_null() {
                return false;
            }
            if IsIconic(f.hwnd) != 0 {
                ShowWindow(f.hwnd, SW_RESTORE);
            }
            SetForegroundWindow(f.hwnd) != 0
        }
    }
}

#[cfg(not(windows))]
mod windows_ui {
    pub fn foreground_pid() -> Option<u32> {
        None
    }
    pub fn idle_ms() -> u64 {
        0
    }
    pub fn focus(_pid: u32) -> bool {
        false
    }
}

pub use windows_ui::{focus, foreground_pid, idle_ms};

#[cfg(not(windows))]
mod win {
    use super::*;
    pub enum Lock {
        Owned,
        #[allow(dead_code)]
        HeldElsewhere,
    }
    pub fn enable_multi_instance() -> Result<Lock> {
        Ok(Lock::Owned)
    }
    pub fn disable_multi_instance() {}
    pub fn multi_instance_active() -> bool {
        false
    }
    pub fn spawn(_uri: &str) -> Result<()> {
        Err(anyhow!("Launching Roblox is only supported on Windows"))
    }
    pub fn set_priority(_pid: u32, _level: &str) {}
}

pub use win::{disable_multi_instance, enable_multi_instance, multi_instance_active, set_priority, spawn, Lock};
