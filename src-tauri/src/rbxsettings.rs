//! Roblox performance settings. Only two things are touched:
//! - FastFlags that are on Roblox's allowlist, written to ClientAppSettings.json
//! - The frame rate cap in Roblox's own GlobalBasicSettings_13.xml (the same
//!   value as the in-game "Maximum Frame Rate" option)

use crate::store::Settings;
use anyhow::Result;
use serde_json::{Map, Value};
use std::fs;
use std::path::PathBuf;

/// Every flag Umbra may write. Anything else in the file is left alone.
const MANAGED: &[&str] = &[
    "FFlagDebugGraphicsPreferD3D11",
    "FFlagDebugGraphicsPreferVulkan",
    "FFlagDebugGraphicsPreferOpenGL",
    "FIntDebugForceMSAASamples",
    "DFFlagTextureQualityOverrideEnabled",
    "DFIntTextureQualityOverride",
    "DFIntDebugFRMQualityLevelOverride",
    "FIntFRMMaxGrassDistance",
    "FIntFRMMinGrassDistance",
    "FFlagDebugSkyGray",
    "FFlagHandleAltEnterFullscreenManually",
    "DFFlagDisableDPIScale",
    "DFIntCSGLevelOfDetailSwitchingDistance",
    "DFIntCSGLevelOfDetailSwitchingDistanceL12",
    "DFIntCSGLevelOfDetailSwitchingDistanceL23",
    "DFIntCSGLevelOfDetailSwitchingDistanceL34",
    "DFFlagDebugPauseVoxelizer",
];

pub fn flags_for(s: &Settings) -> Map<String, Value> {
    let mut m = Map::new();
    let mut set = |k: &str, v: String| {
        m.insert(k.to_string(), Value::String(v));
    };
    match s.renderer.as_str() {
        "d3d11" => set("FFlagDebugGraphicsPreferD3D11", "True".into()),
        "vulkan" => set("FFlagDebugGraphicsPreferVulkan", "True".into()),
        "opengl" => set("FFlagDebugGraphicsPreferOpenGL", "True".into()),
        _ => {}
    }
    if let Some(n) = s.msaa {
        set("FIntDebugForceMSAASamples", n.min(8).to_string());
    }
    if let Some(q) = s.texture_quality {
        set("DFFlagTextureQualityOverrideEnabled", "True".into());
        set("DFIntTextureQualityOverride", q.min(3).to_string());
    }
    if let Some(l) = s.quality_level {
        set("DFIntDebugFRMQualityLevelOverride", l.clamp(1, 21).to_string());
    }
    if s.disable_grass {
        set("FIntFRMMaxGrassDistance", "0".into());
        set("FIntFRMMinGrassDistance", "0".into());
    }
    if s.gray_sky {
        set("FFlagDebugSkyGray", "True".into());
    }
    if s.exclusive_fullscreen {
        set("FFlagHandleAltEnterFullscreenManually", "False".into());
    }
    if s.disable_dpi_scale {
        set("DFFlagDisableDPIScale", "True".into());
    }
    if s.low_detail_geometry {
        for k in [
            "DFIntCSGLevelOfDetailSwitchingDistance",
            "DFIntCSGLevelOfDetailSwitchingDistanceL12",
            "DFIntCSGLevelOfDetailSwitchingDistanceL23",
            "DFIntCSGLevelOfDetailSwitchingDistanceL34",
        ] {
            set(k, "0".into());
        }
    }
    if s.pause_voxelizer {
        set("DFFlagDebugPauseVoxelizer", "True".into());
    }
    m
}

fn roblox_root() -> Option<PathBuf> {
    dirs::data_local_dir().map(|d| d.join("Roblox"))
}

/// Every installed Roblox player version folder.
fn version_dirs() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(r) = roblox_root() {
        roots.push(r.join("Versions"));
    }
    roots.push(PathBuf::from(r"C:\Program Files (x86)\Roblox\Versions"));
    roots.push(PathBuf::from(r"C:\Program Files\Roblox\Versions"));
    let mut out = Vec::new();
    for root in roots {
        if let Ok(rd) = fs::read_dir(&root) {
            for e in rd.flatten() {
                let p = e.path();
                if p.join(crate::launch::PLAYER_EXE).is_file() {
                    out.push(p);
                }
            }
        }
    }
    out
}

pub fn apply_flags(s: &Settings) -> Result<usize> {
    let ours = flags_for(s);
    let dirs = version_dirs();
    for dir in &dirs {
        let cs = dir.join("ClientSettings");
        fs::create_dir_all(&cs)?;
        let file = cs.join("ClientAppSettings.json");
        let mut obj: Map<String, Value> = fs::read(&file)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        for k in MANAGED {
            obj.remove(*k);
        }
        for (k, v) in &ours {
            obj.insert(k.clone(), v.clone());
        }
        fs::write(&file, serde_json::to_vec_pretty(&Value::Object(obj))?)?;
    }
    Ok(dirs.len())
}

fn basic_file() -> Option<PathBuf> {
    roblox_root().map(|r| r.join("GlobalBasicSettings_13.xml"))
}

/// Current (frame rate cap, saved quality level) from Roblox's settings file.
pub fn read_basic() -> (Option<i64>, Option<i64>) {
    let Some(xml) = basic_file().and_then(|f| fs::read_to_string(f).ok()) else {
        return (None, None);
    };
    let grab = |pat: &str| {
        regex::Regex::new(pat)
            .ok()
            .and_then(|re| re.captures(&xml).and_then(|c| c[1].parse::<i64>().ok()))
    };
    (
        grab(r#"<int name="FramerateCap">(-?\d+)</int>"#),
        grab(r#"<token name="SavedQualityLevel">(\d+)</token>"#),
    )
}

/// Makes Roblox's settings file read-only (or writable again), so a client
/// can't save its own frame rate over the one Umbra set for the next launch.
pub fn set_readonly(on: bool) {
    let Some(file) = basic_file() else { return };
    if let Ok(meta) = fs::metadata(&file) {
        let mut perms = meta.permissions();
        if perms.readonly() != on {
            #[allow(clippy::permissions_set_readonly_false)]
            perms.set_readonly(on);
            let _ = fs::set_permissions(&file, perms);
        }
    }
}

/// Writes the frame rate cap and/or quality level, and turns fullscreen off.
/// Values that aren't in the file already are left alone.
pub fn write_basic(fps: Option<i64>, quality: Option<i64>) -> Result<()> {
    let Some(file) = basic_file() else { return Ok(()) };
    let Ok(mut xml) = fs::read_to_string(&file) else { return Ok(()) };
    let orig = xml.clone();
    if let Some(f) = fps {
        let re = regex::Regex::new(r#"<int name="FramerateCap">-?\d+</int>"#)?;
        xml = re
            .replace(&xml, format!(r#"<int name="FramerateCap">{f}</int>"#).as_str())
            .into_owned();
    }
    if let Some(q) = quality {
        let re = regex::Regex::new(r#"<token name="SavedQualityLevel">\d+</token>"#)?;
        xml = re
            .replace(&xml, format!(r#"<token name="SavedQualityLevel">{q}</token>"#).as_str())
            .into_owned();
    }
    // Clients always open windowed, so tiling and multi-instance behave.
    xml = xml.replace(r#"<bool name="Fullscreen">true</bool>"#, r#"<bool name="Fullscreen">false</bool>"#);
    if xml != orig {
        fs::write(&file, xml)?;
    }
    Ok(())
}
