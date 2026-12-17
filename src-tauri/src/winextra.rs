//! Per-client audio mute and window tiling.

#[cfg(windows)]
mod imp {
    use windows::core::Interface;
    use windows::Win32::Media::Audio::{
        eConsole, eRender, IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator,
        ISimpleAudioVolume, MMDeviceEnumerator,
    };
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED};
    use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM, RECT};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindow, GetWindowThreadProcessId, IsWindowVisible, SetWindowPos, ShowWindow,
        SystemParametersInfoW, GW_OWNER, HWND_TOP, SPI_GETWORKAREA, SWP_NOZORDER, SWP_SHOWWINDOW, SW_RESTORE,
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

    /// Arranges client windows on the primary screen. With `main_focus`, the
    /// first window takes the left 60% and the rest stack on the right.
    pub fn tile(pids: &[u32], main_focus: bool) -> usize {
        let wins: Vec<HWND> = pids.iter().filter_map(|p| window_of(*p)).collect();
        if wins.is_empty() {
            return 0;
        }
        let mut area = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
        unsafe { SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut area as *mut RECT as *mut _, 0) };
        let (x0, y0) = (area.left, area.top);
        let (w, h) = (area.right - area.left, area.bottom - area.top);

        let mut rects = Vec::new();
        if main_focus && wins.len() > 1 {
            let mw = w * 3 / 5;
            rects.push((x0, y0, mw, h));
            let rest = (wins.len() - 1) as i32;
            let rh = h / rest;
            for i in 0..rest {
                rects.push((x0 + mw, y0 + i * rh, w - mw, rh));
            }
        } else {
            let n = wins.len() as i32;
            let cols = (n as f64).sqrt().ceil() as i32;
            let rows = (n + cols - 1) / cols;
            let (cw, ch) = (w / cols, h / rows);
            for i in 0..n {
                rects.push((x0 + (i % cols) * cw, y0 + (i / cols) * ch, cw, ch));
            }
        }
        for (hwnd, (x, y, rw, rh)) in wins.iter().zip(rects) {
            unsafe {
                ShowWindow(*hwnd, SW_RESTORE);
                SetWindowPos(*hwnd, HWND_TOP, x, y, rw, rh, SWP_NOZORDER | SWP_SHOWWINDOW);
            }
        }
        wins.len()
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
}

pub use imp::{set_muted, tile};
