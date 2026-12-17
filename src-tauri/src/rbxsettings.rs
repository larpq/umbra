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

/// Sets Roblox's own frame rate cap. Roblox rewrites this file when it
/// closes, so this is only applied while no client is running.
pub fn apply_fps_cap(cap: u32) -> Result<bool> {
    let Some(root) = roblox_root() else { return Ok(false) };
    let file = root.join("GlobalBasicSettings_13.xml");
    let Ok(xml) = fs::read_to_string(&file) else { return Ok(false) };
    let re = regex::Regex::new(r#"<int name="FramerateCap">-?\d+</int>"#)?;
    if !re.is_match(&xml) {
        return Ok(false);
    }
    let cap = cap.clamp(30, 240);
    let next = re.replace(&xml, format!(r#"<int name="FramerateCap">{cap}</int>"#).as_str());
    if next != xml {
        fs::write(&file, next.as_bytes())?;
    }
    Ok(true)
}
