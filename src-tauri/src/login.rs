//! Sign in through Roblox's own login page in a private window, then read the
//! session cookie from that window. The password never passes through Umbra.

use anyhow::{anyhow, Result};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager, Url, WebviewUrl, WebviewWindowBuilder};

pub async fn sign_in(app: AppHandle) -> Result<String> {
    let label = format!("login-{:x}", rand::random::<u32>());
    let win = WebviewWindowBuilder::new(
        &app,
        &label,
        WebviewUrl::External("https://www.roblox.com/login".parse()?),
    )
    .title("Sign in to Roblox")
    .inner_size(460.0, 720.0)
    .resizable(true)
    .incognito(true)
    .center()
    .build()?;

    let site: Url = "https://www.roblox.com/".parse()?;
    let started = Instant::now();
    loop {
        tokio::time::sleep(Duration::from_millis(800)).await;
        if app.get_webview_window(&label).is_none() {
            return Err(anyhow!("Sign-in window was closed"));
        }
        if started.elapsed() > Duration::from_secs(15 * 60) {
            let _ = win.close();
            return Err(anyhow!("Sign-in timed out"));
        }
        let w = win.clone();
        let site = site.clone();
        // Reading cookies must happen off the main thread on Windows.
        let found = tauri::async_runtime::spawn_blocking(move || {
            w.cookies_for_url(site).ok().and_then(|cs| {
                cs.into_iter()
                    .find(|c| c.name() == ".ROBLOSECURITY" && !c.value().is_empty())
                    .map(|c| c.value().to_string())
            })
        })
        .await
        .ok()
        .flatten();
        if let Some(cookie) = found {
            let _ = win.close();
            return Ok(cookie);
        }
    }
}
