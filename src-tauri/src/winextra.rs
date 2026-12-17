//! Per-client audio mute, window tiling, minimize/restore and the anti-AFK
//! cycle. Window tools work on every Roblox window, tracked by Umbra or not.

#[cfg(windows)]
mod imp {
    use windows::core::Interface;
    use windows::Win32::Media::Audio::{
        eConsole, eRender, IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator,
        ISimpleAudioVolume, MMDeviceEnumerator,
    };
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED};
    use std::thread::sleep;
    use std::time::Duration;
    use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM, POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_ESCAPE, VK_MENU,
    };
    use windows_sys::Win32::UI::Shell::{Shell_NotifyIconW, NIM_DELETE, NOTIFYICONDATAW};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        FindWindowExW, FindWindowW, GetClientRect, PostMessageW, HWND_MESSAGE, WM_CLOSE, WM_MOUSEMOVE,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetSystemMetrics, GetWindowLongPtrW, GetWindowRect, GetWindowTextW, IsZoomed, SetWindowLongPtrW,
        SetWindowTextW, GWL_EXSTYLE, MB_ICONEXCLAMATION, SM_CXSCREEN, SWP_NOACTIVATE, SW_SHOWNOACTIVATE,
        WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    };
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, SetInformationJobObject, JobObjectCpuRateControlInformation,
        JOBOBJECT_CPU_RATE_CONTROL_INFORMATION, JOBOBJECT_CPU_RATE_CONTROL_INFORMATION_0,
        JOB_OBJECT_CPU_RATE_CONTROL_ENABLE, JOB_OBJECT_CPU_RATE_CONTROL_HARD_CAP,
    };
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_QUOTA, PROCESS_TERMINATE,
        PROCESS_SYNCHRONIZE,
    };
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Diagnostics::Debug::MessageBeep;
    use std::collections::HashMap;
    use std::sync::Mutex;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetCursorPos, GetForegroundWindow, GetWindow, GetWindowThreadProcessId, IsIconic,
        IsWindowVisible, SetForegroundWindow, SetWindowPos, ShowWindow, GW_OWNER, HWND_TOP, SWP_SHOWWINDOW,
        SW_MINIMIZE, SW_RESTORE,
    };

    /// Mutes or unmutes every audio session that belongs to these processes.
    /// Returns how many sessions changed (0 if the client hasn't played sound yet).
    pub fn set_muted(pids: &[(u32, bool)]) -> usize {
        let mut changed = 0;
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let Ok(en) = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) else {
                return 0;
            };
            let Ok(dev) = en.GetDefaultAudioEndpoint(eRender, eConsole) else { return 0 };
            let Ok(mgr) = dev.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else { return 0 };
            let Ok(sessions) = mgr.GetSessionEnumerator() else { return 0 };
            let n = sessions.GetCount().unwrap_or(0);
            for i in 0..n {
                let Ok(ctl) = sessions.GetSession(i) else { continue };
                let Ok(ctl2) = ctl.cast::<IAudioSessionControl2>() else { continue };
                let Ok(pid) = ctl2.GetProcessId() else { continue };
                if let Some((_, mute)) = pids.iter().find(|(p, _)| *p == pid) {
                    if let Ok(vol) = ctl.cast::<ISimpleAudioVolume>() {
                        let now = vol.GetMute().map(|b| b.as_bool()).unwrap_or(!*mute);
                        if now != *mute && vol.SetMute(*mute, std::ptr::null()).is_ok() {
                            changed += 1;
                        }
                    }
                }
            }
        }
        changed
    }

    struct Find {
        pid: u32,
        hwnd: HWND,
    }

    unsafe extern "system" fn each(hwnd: HWND, lp: LPARAM) -> BOOL {
        let f = &mut *(lp as *mut Find);
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == f.pid && IsWindowVisible(hwnd) != 0 && GetWindow(hwnd, GW_OWNER).is_null() {
            f.hwnd = hwnd;
            return 0;
        }
        1
    }

    fn window_of(pid: u32) -> Option<HWND> {
        let mut f = Find { pid, hwnd: std::ptr::null_mut() };
        unsafe { EnumWindows(Some(each), &mut f as *mut Find as LPARAM) };
        (!f.hwnd.is_null()).then_some(f.hwnd)
    }

    /// Roblox won't draw properly below this size, so tiles never go smaller;
    /// with many clients they overlap instead.
    const MIN_W: i32 = 800;
    const MIN_H: i32 = 600;

    /// Work area of the monitor under the mouse.
    fn work_area() -> RECT {
        unsafe {
            let mut pt = POINT { x: 0, y: 0 };
            GetCursorPos(&mut pt);
            let mon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
            let mut mi: MONITORINFO = std::mem::zeroed();
            mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            if GetMonitorInfoW(mon, &mut mi) != 0 {
                mi.rcWork
            } else {
                RECT { left: 0, top: 0, right: 1920, bottom: 1080 }
            }
        }
    }

    /// Spreads `n` tiles of size `t` across `total`, overlapping if needed.
    fn spread(n: i32, t: i32, total: i32) -> Vec<i32> {
        if n <= 1 {
            return vec![0];
        }
        let step = (total - t) as f64 / (n - 1) as f64;
        (0..n).map(|i| (i as f64 * step).round() as i32).collect()
    }

    /// Arranges client windows on the monitor under the mouse. With
    /// `main_focus`, the first window takes the left 60% and the rest stack
    /// on the right.
    pub fn tile(pids: &[u32], main_focus: bool) -> usize {
        let wins: Vec<HWND> = pids.iter().filter_map(|p| window_of(*p)).collect();
        if wins.is_empty() {
            return 0;
        }
        let area = work_area();
        let (x0, y0) = (area.left, area.top);
        let (w, h) = (area.right - area.left, area.bottom - area.top);

        let mut rects = Vec::new();
        if main_focus && wins.len() > 1 {
            let mw = (w * 3 / 5).max(MIN_W.min(w));
            rects.push((x0, y0, mw, h));
            let rest = (wins.len() - 1) as i32;
            let sw = (w - mw).max(MIN_W.min(w));
            let sh = (h / rest).max(MIN_H.min(h));
            for y in spread(rest, sh, h) {
                rects.push((x0 + w - sw, y0 + y, sw, sh));
            }
        } else {
            let n = wins.len() as i32;
            let cols = (n as f64).sqrt().ceil() as i32;
            let rows = (n + cols - 1) / cols;
            let cw = (w / cols).max(MIN_W.min(w));
            let ch = (h / rows).max(MIN_H.min(h));
            let xs = spread(cols, cw, w);
            let ys = spread(rows, ch, h);
            for i in 0..n {
                rects.push((x0 + xs[(i % cols) as usize], y0 + ys[(i / cols) as usize], cw, ch));
            }
        }
        // One window at a time with short pauses: Roblox resizes its own
        // window when it's restored, and moving the next one too soon can
        // leave windows half-placed.
        for (hwnd, (x, y, rw, rh)) in wins.iter().zip(rects) {
            unsafe {
                if IsIconic(*hwnd) != 0 || IsZoomed(*hwnd) != 0 {
                    ShowWindow(*hwnd, SW_RESTORE);
                    sleep(Duration::from_millis(140));
                }
                for _ in 0..3 {
                    SetWindowPos(*hwnd, HWND_TOP, x, y, rw, rh, SWP_SHOWWINDOW | SWP_NOACTIVATE);
                    sleep(Duration::from_millis(90));
                    let mut r: RECT = std::mem::zeroed();
                    GetWindowRect(*hwnd, &mut r);
                    if (r.left - x).abs() <= 2 && (r.top - y).abs() <= 2 && (r.right - r.left - rw).abs() <= 2 {
                        break;
                    }
                }
            }
        }
        wins.len()
    }

    /// Minimizes or restores every client window. Returns how many changed.
    pub fn show_all(pids: &[u32], minimize: bool) -> usize {
        let mut n = 0;
        for hwnd in pids.iter().filter_map(|p| window_of(*p)) {
            if n > 0 {
                sleep(Duration::from_millis(60));
            }
            unsafe {
                ShowWindow(hwnd, if minimize { SW_MINIMIZE } else { SW_RESTORE });
                if !minimize {
                    SetWindowPos(hwnd, HWND_TOP, 0, 0, 0, 0, 0x0001 | 0x0002 | SWP_SHOWWINDOW); // NOSIZE | NOMOVE
                }
            }
            n += 1;
        }
        n
    }

    fn key(vk: VIRTUAL_KEY, up: bool) -> INPUT {
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT { wVk: vk, wScan: 0, dwFlags: if up { KEYEVENTF_KEYUP } else { 0 }, time: 0, dwExtraInfo: 0 },
            },
        }
    }

    fn send(keys: &[INPUT]) {
        unsafe { SendInput(keys.len() as u32, keys.as_ptr(), std::mem::size_of::<INPUT>() as i32) };
    }

    /// Windows only lets the active app change focus; a tap of Alt counts as
    /// user input so the switch is allowed.
    fn bring_front(hwnd: HWND) {
        send(&[key(VK_MENU, false), key(VK_MENU, true)]);
        unsafe { SetForegroundWindow(hwnd) };
    }

    /// Focuses each client, taps Escape twice (opens and closes Roblox's menu,
    /// which counts as activity), and puts minimized ones back. Focus returns
    /// to whatever window was active before. Blocks for about a second per client.
    pub fn anti_afk(pids: &[u32], fast: bool) -> usize {
        let (pre, gap) = if fast { (60, 110) } else { (300, 300) };
        let prev = unsafe { GetForegroundWindow() };
        let mut n = 0;
        for hwnd in pids.iter().filter_map(|p| window_of(*p)) {
            let was_min = unsafe { IsIconic(hwnd) } != 0;
            if was_min {
                unsafe { ShowWindow(hwnd, SW_RESTORE) };
            }
            bring_front(hwnd);
            sleep(Duration::from_millis(pre));
            for _ in 0..2 {
                send(&[key(VK_ESCAPE, false), key(VK_ESCAPE, true)]);
                sleep(Duration::from_millis(gap));
            }
            if was_min {
                unsafe { ShowWindow(hwnd, SW_MINIMIZE) };
            }
            n += 1;
        }
        if !prev.is_null() {
            bring_front(prev);
        }
        n
    }

    // ---- Titles, throttling, exit codes, misc -------------------------------

    /// Sets the client's window title if it isn't already that.
    pub fn set_title(pid: u32, title: &str) {
        let Some(h) = window_of(pid) else { return };
        let want: Vec<u16> = title.encode_utf16().collect();
        let mut buf = [0u16; 256];
        let n = unsafe { GetWindowTextW(h, buf.as_mut_ptr(), buf.len() as i32) } as usize;
        if buf[..n] != want[..] {
            let mut z = want.clone();
            z.push(0);
            unsafe { SetWindowTextW(h, z.as_ptr()) };
        }
    }

    static JOBS: Mutex<Option<HashMap<u32, isize>>> = Mutex::new(None);
    static HANDLES: Mutex<Option<HashMap<u32, isize>>> = Mutex::new(None);

    /// Caps a client's CPU use (percent of the whole machine), live. `None`
    /// lifts the cap. Windows enforces it, so the client just runs slower.
    pub fn throttle(pid: u32, percent: Option<u32>) -> bool {
        let mut jobs = JOBS.lock().unwrap();
        let jobs = jobs.get_or_insert_with(HashMap::new);
        unsafe {
            let job = match jobs.get(&pid) {
                Some(j) => *j as windows_sys::Win32::Foundation::HANDLE,
                None => {
                    if percent.is_none() {
                        return true;
                    }
                    let j = CreateJobObjectW(std::ptr::null(), std::ptr::null());
                    if j.is_null() {
                        return false;
                    }
                    let h = OpenProcess(PROCESS_SET_QUOTA | PROCESS_TERMINATE, 0, pid);
                    if h.is_null() {
                        CloseHandle(j);
                        return false;
                    }
                    let ok = AssignProcessToJobObject(j, h) != 0;
                    CloseHandle(h);
                    if !ok {
                        CloseHandle(j);
                        return false;
                    }
                    jobs.insert(pid, j as isize);
                    j
                }
            };
            let info = JOBOBJECT_CPU_RATE_CONTROL_INFORMATION {
                ControlFlags: if percent.is_some() { JOB_OBJECT_CPU_RATE_CONTROL_ENABLE | JOB_OBJECT_CPU_RATE_CONTROL_HARD_CAP } else { 0 },
                Anonymous: JOBOBJECT_CPU_RATE_CONTROL_INFORMATION_0 { CpuRate: percent.unwrap_or(100).clamp(1, 100) * 100 },
            };
            SetInformationJobObject(
                job,
                JobObjectCpuRateControlInformation,
                &info as *const _ as *const _,
                std::mem::size_of::<JOBOBJECT_CPU_RATE_CONTROL_INFORMATION>() as u32,
            ) != 0
        }
    }

    /// Keeps a handle to the process so its exit code can be read after it exits.
    pub fn watch_exit(pid: u32) {
        let mut hs = HANDLES.lock().unwrap();
        let hs = hs.get_or_insert_with(HashMap::new);
        if hs.contains_key(&pid) {
            return;
        }
        let h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE, 0, pid) };
        if !h.is_null() {
            hs.insert(pid, h as isize);
        }
    }

    /// Exit code of a watched process that has exited; forgets it.
    pub fn exit_code(pid: u32) -> Option<u32> {
        let h = HANDLES.lock().unwrap().as_mut()?.remove(&pid)? as windows_sys::Win32::Foundation::HANDLE;
        let mut code = 0u32;
        let ok = unsafe { GetExitCodeProcess(h, &mut code) } != 0;
        unsafe { CloseHandle(h) };
        if let Some(j) = JOBS.lock().unwrap().as_mut().and_then(|m| m.remove(&pid)) {
            unsafe { CloseHandle(j as windows_sys::Win32::Foundation::HANDLE) };
        }
        ok.then_some(code)
    }

    pub fn beep() {
        unsafe { MessageBeep(MB_ICONEXCLAMATION) };
    }

    /// Cursor position and the primary screen's width.
    pub fn cursor() -> (i32, i32, i32) {
        let mut pt = POINT { x: 0, y: 0 };
        unsafe {
            GetCursorPos(&mut pt);
            (pt.x, pt.y, GetSystemMetrics(SM_CXSCREEN))
        }
    }

    /// Makes a window never take focus or show in the taskbar (the island).
    pub fn make_overlay(hwnd: isize) {
        unsafe {
            let h = hwnd as HWND;
            let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
            SetWindowLongPtrW(h, GWL_EXSTYLE, ex | (WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW) as isize);
        }
    }

    /// Shows a window without taking focus from the game.
    pub fn show_quiet(hwnd: isize, show: bool) {
        unsafe { ShowWindow(hwnd as HWND, if show { SW_SHOWNOACTIVATE } else { 0 }) };
    }

    // ---- Tray cleanup -------------------------------------------------------

    struct All {
        pid: u32,
        out: Vec<isize>,
    }

    unsafe extern "system" fn each_all(hwnd: HWND, lp: LPARAM) -> BOOL {
        let f = &mut *(lp as *mut All);
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == f.pid {
            f.out.push(hwnd as isize);
        }
        1
    }

    /// Every top-level and message-only window a process owns, hidden ones
    /// included (the tray icon belongs to one of those).
    pub fn windows_of(pid: u32) -> Vec<isize> {
        let mut f = All { pid, out: Vec::new() };
        unsafe {
            EnumWindows(Some(each_all), &mut f as *mut All as LPARAM);
            let mut h: HWND = std::ptr::null_mut();
            loop {
                h = FindWindowExW(HWND_MESSAGE, h, std::ptr::null(), std::ptr::null());
                if h.is_null() {
                    break;
                }
                let mut p = 0u32;
                GetWindowThreadProcessId(h, &mut p);
                if p == pid {
                    f.out.push(h as isize);
                }
            }
        }
        f.out
    }

    /// Removes tray icons left behind by a client that has exited. Windows
    /// only removes an icon when its app does, so a closed or crashed client
    /// leaves a dead one until the mouse passes over it.
    pub fn forget_tray(hwnds: &[isize]) {
        unsafe {
            for &h in hwnds {
                for uid in 0..16u32 {
                    let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
                    nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
                    nid.hWnd = h as HWND;
                    nid.uID = uid;
                    Shell_NotifyIconW(NIM_DELETE, &nid);
                }
            }
        }
        sweep_tray();
    }

    /// Older taskbars drop dead icons when the mouse moves over them, so
    /// pretend it did. Does nothing where those windows don't exist.
    fn sweep_tray() {
        let w = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
        unsafe {
            let mut bars = Vec::new();
            let tray = FindWindowW(w("Shell_TrayWnd").as_ptr(), std::ptr::null());
            let mut h = tray;
            for class in ["TrayNotifyWnd", "SysPager", "ToolbarWindow32"] {
                if h.is_null() {
                    break;
                }
                h = FindWindowExW(h, std::ptr::null_mut(), w(class).as_ptr(), std::ptr::null());
            }
            bars.push(h);
            let over = FindWindowW(w("NotifyIconOverflowWindow").as_ptr(), std::ptr::null());
            if !over.is_null() {
                bars.push(FindWindowExW(over, std::ptr::null_mut(), w("ToolbarWindow32").as_ptr(), std::ptr::null()));
            }
            for bar in bars.into_iter().filter(|b| !b.is_null()) {
                let mut r: RECT = std::mem::zeroed();
                GetClientRect(bar, &mut r);
                let mut y = 0;
                while y < r.bottom {
                    let mut x = 0;
                    while x < r.right {
                        PostMessageW(bar, WM_MOUSEMOVE, 0, ((y << 16) | (x & 0xffff)) as LPARAM);
                        x += 6;
                    }
                    y += 6;
                }
            }
        }
    }

    /// Asks a client to close like the user clicked X, so it cleans up after
    /// itself. Returns false if it has no window to ask.
    pub fn close_gracefully(pid: u32) -> bool {
        let wins = windows_of(pid);
        let mut sent = false;
        for h in wins {
            let h = h as HWND;
            unsafe {
                if IsWindowVisible(h) != 0 && GetWindow(h, GW_OWNER).is_null() {
                    PostMessageW(h, WM_CLOSE, 0, 0);
                    sent = true;
                }
            }
        }
        sent
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn set_muted(_pids: &[(u32, bool)]) -> usize {
        0
    }
    pub fn tile(_pids: &[u32], _main_focus: bool) -> usize {
        0
    }
    pub fn show_all(_pids: &[u32], _minimize: bool) -> usize {
        0
    }
    pub fn anti_afk(_pids: &[u32], _fast: bool) -> usize {
        0
    }
    pub fn windows_of(_pid: u32) -> Vec<isize> {
        Vec::new()
    }
    pub fn forget_tray(_hwnds: &[isize]) {}
    pub fn close_gracefully(_pid: u32) -> bool {
        false
    }
    pub fn set_title(_pid: u32, _title: &str) {}
    pub fn throttle(_pid: u32, _percent: Option<u32>) -> bool {
        false
    }
    pub fn watch_exit(_pid: u32) {}
    pub fn exit_code(_pid: u32) -> Option<u32> {
        None
    }
    pub fn beep() {}
    pub fn cursor() -> (i32, i32, i32) {
        (0, 0, 0)
    }
    pub fn make_overlay(_hwnd: isize) {}
    pub fn show_quiet(_hwnd: isize, _show: bool) {}
}

pub use imp::{
    anti_afk, beep, close_gracefully, cursor, exit_code, forget_tray, make_overlay, set_muted, set_title, show_all,
    show_quiet, throttle, tile, watch_exit, windows_of,
};
