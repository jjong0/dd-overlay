//! Persistent settings stored at `<app_config_dir>/settings.json`.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    /// DD1 profile folder, e.g. `.../Steam/userdata/<id>/262060/remote/profile_0`
    pub save_dir: Option<String>,
    /// Override for the log folder. `None` = `<app_data_dir>/logs`.
    pub log_dir: Option<String>,
    /// Start watching automatically on launch when `save_dir` is valid.
    pub auto_start: bool,
    /// DD1 install folder override. `None` = auto-detect via Steam libraries.
    pub game_dir: Option<String>,
    /// Recommendation scoring: "safe" (default) | "balanced" | "fast"
    pub advice_preset: Option<String>,
    /// In-game HUD placement
    pub hud: HudConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct HudConfig {
    pub enabled: bool,
    /// Shift of the battle labels as a fraction of the game width/height
    pub offset_x: f64,
    pub offset_y: f64,
    /// Horizontal spacing multiplier between ranks
    pub spread: f64,
    /// Draw rank markers to line the labels up with the characters
    pub calibrate: bool,
}

impl Default for HudConfig {
    fn default() -> Self {
        HudConfig { enabled: true, offset_x: 0.0, offset_y: 0.0, spread: 1.0, calibrate: false }
    }
}

fn settings_path(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app.path().app_config_dir().map_err(|e| e.to_string())?;
    Ok(dir.join("settings.json"))
}

pub fn load(app: &AppHandle) -> Settings {
    settings_path(app)
        .ok()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save(app: &AppHandle, s: &Settings) -> Result<(), String> {
    let p = settings_path(app)?;
    if let Some(parent) = p.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let text = serde_json::to_string_pretty(s).map_err(|e| e.to_string())?;
    std::fs::write(&p, text).map_err(|e| format!("{}: {e}", p.display()))
}

pub fn default_log_dir(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(app
        .path()
        .app_data_dir()
        .map_err(|e| e.to_string())?
        .join("logs"))
}

pub fn resolved_log_dir(app: &AppHandle, s: &Settings) -> Result<PathBuf, String> {
    match s.log_dir.as_deref().map(str::trim) {
        Some(d) if !d.is_empty() => Ok(PathBuf::from(d)),
        _ => default_log_dir(app),
    }
}

pub fn is_persist_file(p: &Path) -> bool {
    p.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.starts_with("persist.") && n.ends_with(".json"))
}

pub fn list_persist_files(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let rd = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut v: Vec<PathBuf> = rd
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_file() && is_persist_file(p))
        .collect();
    v.sort();
    Ok(v)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DirCheck {
    pub ok: bool,
    pub message: String,
    pub files: Vec<String>,
}

pub fn check_save_dir(dir: &str) -> DirCheck {
    let p = Path::new(dir.trim());
    if dir.trim().is_empty() {
        return DirCheck { ok: false, message: "경로가 비어 있습니다.".into(), files: vec![] };
    }
    if !p.is_dir() {
        return DirCheck { ok: false, message: "폴더가 존재하지 않습니다.".into(), files: vec![] };
    }
    match list_persist_files(p) {
        Ok(files) if files.is_empty() => DirCheck {
            ok: false,
            message: "persist.*.json 파일이 없습니다. profile_N 폴더를 지정하세요.".into(),
            files: vec![],
        },
        Ok(files) => DirCheck {
            ok: true,
            message: format!("세이브 파일 {}개 발견", files.len()),
            files: files
                .iter()
                .filter_map(|f| f.file_name().map(|n| n.to_string_lossy().into_owned()))
                .collect(),
        },
        Err(e) => DirCheck { ok: false, message: e, files: vec![] },
    }
}

/// Finds `<Steam>/userdata/*/262060/remote/profile_*` candidates.
pub fn detect_save_dirs() -> Vec<String> {
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Some(p) = steam_path_from_registry() {
        roots.push(p);
    }
    for d in [r"C:\Program Files (x86)\Steam", r"C:\Program Files\Steam"] {
        roots.push(PathBuf::from(d));
    }

    let mut out: Vec<String> = Vec::new();
    for root in roots {
        let Ok(users) = std::fs::read_dir(root.join("userdata")) else { continue };
        for user in users.flatten() {
            let remote = user.path().join("262060").join("remote");
            let Ok(profiles) = std::fs::read_dir(&remote) else { continue };
            for prof in profiles.flatten() {
                let p = prof.path();
                let is_profile = p.is_dir()
                    && p.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.starts_with("profile_"));
                if is_profile {
                    let s = p.to_string_lossy().into_owned();
                    let key = s.to_lowercase();
                    if !out.iter().any(|o| o.to_lowercase() == key) {
                        out.push(s);
                    }
                }
            }
        }
    }
    out
}

/// All Steam library roots: the Steam folder itself plus every `"path"` in
/// `steamapps/libraryfolders.vdf`.
pub fn steam_libraries() -> Vec<PathBuf> {
    let mut steam_roots: Vec<PathBuf> = Vec::new();
    if let Some(p) = steam_path_from_registry() {
        steam_roots.push(p);
    }
    steam_roots.push(PathBuf::from(r"C:\Program Files (x86)\Steam"));
    steam_roots.push(PathBuf::from(r"C:\Program Files\Steam"));

    let mut libs: Vec<PathBuf> = Vec::new();
    let mut push = |p: PathBuf| {
        let key = p.to_string_lossy().to_lowercase().replace('/', "\\");
        if !libs.iter().any(|l| l.to_string_lossy().to_lowercase().replace('/', "\\") == key) {
            libs.push(p);
        }
    };
    for root in steam_roots {
        if !root.is_dir() {
            continue;
        }
        push(root.clone());
        let vdf = root.join("steamapps").join("libraryfolders.vdf");
        if let Ok(text) = std::fs::read_to_string(vdf) {
            for line in text.lines() {
                let parts: Vec<&str> = line.split('"').collect();
                // line looks like:  \t\t"path"\t\t"D:\\SteamLibrary"
                if parts.len() >= 4 && parts[1] == "path" {
                    push(PathBuf::from(parts[3].replace("\\\\", "\\")));
                }
            }
        }
    }
    libs
}

#[cfg(windows)]
fn steam_path_from_registry() -> Option<PathBuf> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let out = std::process::Command::new("reg")
        .args(["query", r"HKCU\Software\Valve\Steam", "/v", "SteamPath"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().find(|l| l.contains("SteamPath"))?;
    let value = line.split("REG_SZ").nth(1)?.trim();
    (!value.is_empty()).then(|| PathBuf::from(value.replace('/', "\\")))
}

#[cfg(not(windows))]
fn steam_path_from_registry() -> Option<PathBuf> {
    None
}
