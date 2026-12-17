# Umbra

A minimal, fast Roblox launcher for Windows. Pure black (OLED) interface, about 10 MB installed.

## Features

- **Accounts.** Sign in through Roblox's own login page in a private window, or paste a session cookie. Rename, reorder, and check which sessions have expired.
- **Multi-instance.** Run several Roblox clients at once, each on a different account, with a configurable delay between launches.
- **Play as.** Pick one or many accounts in the top bar; every Play and Join button launches all of them.
- **Discover.** Search every Roblox experience, or paste a place ID or link.
- **Servers.** Browse public servers by player count or ping, join a specific server, join the smallest one, or copy a server's join link.
- **Quick join.** Paste a game, server, private server, share or profile link on Home.
- **Friends.** See which friends of each account are online and join them.
- **Outfits.** Swap any account's saved outfits with one click and preview the result.
- **Running.** See every client Umbra started, close them, and turn on auto-rejoin if a client crashes.
- **Performance.** Frame rate cap, graphics API, quality level, anti-aliasing, texture quality, and more, with Performance, Balanced and Potato presets.

## Safety

- Session cookies are encrypted with Windows DPAPI and stored in `%APPDATA%\app.umbra.launcher\umbra.json`. They can only be decrypted by the same Windows user on the same PC and are only ever sent to roblox.com.
- Your password goes straight to Roblox's login page. Umbra never sees it.
- Umbra never modifies or injects into the Roblox client. Multi-instance works by holding the singleton lock Roblox checks at startup, as other account managers do.
- Performance options only write FastFlags on [Roblox's allowlist](https://devforum.roblox.com/t/allowlist-for-local-client-configuration-via-fast-flags/3966569) and the frame rate cap in Roblox's own settings file.

## Install

Download `Umbra_x.y.z_x64-setup.exe` from the [latest release](../../releases/latest). Umbra checks for new versions itself and offers to update; your accounts and settings stay, since they live in `%APPDATA%\app.umbra.launcher`.

## Develop

Needs Node 22+, Rust stable and the WebView2 runtime (built into Windows 11).

```
npm install
npm run tauri dev      # run with hot reload
npm run tauri build    # build the installer
```

Code layout:

- `src-tauri/src/roblox.rs`: Roblox web API client
- `src-tauri/src/launch.rs`: launching, multi-instance, process tracking
- `src-tauri/src/login.rs`: sign-in window
- `src-tauri/src/secret.rs`: cookie encryption
- `src-tauri/src/rbxsettings.rs`: performance settings
- `src/`: React interface
