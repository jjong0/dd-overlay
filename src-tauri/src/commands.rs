use std::path::{Path, PathBuf};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_opener::OpenerExt;

use crate::settings::{self, DirCheck, Settings};
use crate::watcher;
use crate::AppState;

pub const EVENT_CLICK_THROUGH: &str = "click-through-changed";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsView {
    #[serde(flatten)]
    pub settings: Settings,
    pub effective_log_dir: String,
    pub default_log_dir: String,
}

fn view(app: &AppHandle, s: Settings) -> Result<SettingsView, String> {
    Ok(SettingsView {
        effective_log_dir: settings::resolved_log_dir(app, &s)?.to_string_lossy().into_owned(),
        default_log_dir: settings::default_log_dir(app)?.to_string_lossy().into_owned(),
        settings: s,
    })
}

#[tauri::command]
pub fn get_settings(app: AppHandle) -> Result<SettingsView, String> {
    view(&app, settings::load(&app))
}

#[tauri::command]
pub fn save_settings(app: AppHandle, settings: Settings) -> Result<SettingsView, String> {
    let clean = |o: Option<String>| o.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    let s = Settings {
        save_dir: clean(settings.save_dir),
        log_dir: clean(settings.log_dir),
        auto_start: settings.auto_start,
        game_dir: clean(settings.game_dir),
        advice_preset: clean(settings.advice_preset).or_else(|| crate::settings::load(&app).advice_preset),
        // HUD placement is edited through set_hud_config
        hud: crate::settings::load(&app).hud,
    };
    settings::save(&app, &s)?;
    view(&app, s)
}

#[tauri::command]
pub fn check_save_dir(path: String) -> DirCheck {
    settings::check_save_dir(&path)
}

#[tauri::command]
pub fn detect_save_dirs() -> Vec<String> {
    settings::detect_save_dirs()
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WatchStatus {
    pub running: bool,
    pub dir: Option<String>,
    pub log_dir: Option<String>,
    pub baseline_files: usize,
    pub baseline_errors: Vec<String>,
}

fn status_of(h: Option<&watcher::WatchHandle>) -> WatchStatus {
    match h {
        Some(h) => WatchStatus {
            running: true,
            dir: Some(h.dir.to_string_lossy().into_owned()),
            log_dir: Some(h.log_dir.to_string_lossy().into_owned()),
            baseline_files: h.baseline_files,
            baseline_errors: h.baseline_errors.clone(),
        },
        None => WatchStatus {
            running: false,
            dir: None,
            log_dir: None,
            baseline_files: 0,
            baseline_errors: vec![],
        },
    }
}

/// Starts (or restarts) watching using the saved settings.
pub fn start_watch_inner(app: &AppHandle) -> Result<WatchStatus, String> {
    let s = settings::load(app);
    let dir = s.save_dir.clone().ok_or("세이브 폴더가 설정되지 않았습니다.")?;
    let check = settings::check_save_dir(&dir);
    // An empty or missing profile is fine as long as Steam's "remote" folder
    // exists: the game recreates the profile when a new campaign starts.
    let parent_ok = Path::new(dir.trim()).parent().is_some_and(|p| p.is_dir());
    if !check.ok && !parent_ok {
        return Err(check.message);
    }
    let log_dir = settings::resolved_log_dir(app, &s)?;

    let state = app.state::<AppState>();
    let status = {
        let mut guard = state.watch.lock().unwrap();
        *guard = None; // stop the previous watcher first
        let handle = watcher::start(app.clone(), PathBuf::from(dir.trim()), log_dir, state.saves.clone())?;
        *guard = Some(handle);
        status_of(guard.as_ref())
    };
    // New baseline -> full rebuild (no "what changed" summary).
    *state.game_state.lock().unwrap() = None;
    crate::state::rebuild(app, false);
    Ok(status)
}

#[tauri::command]
pub fn get_game_state(state: State<'_, AppState>) -> Option<crate::model::GameState> {
    state.game_state.lock().unwrap().clone()
}

#[tauri::command]
pub fn get_gamedata_status(state: State<'_, AppState>) -> crate::state::GameDataStatus {
    state.gamedata_status.lock().unwrap().clone()
}

#[tauri::command]
pub fn reload_gamedata(app: AppHandle) {
    crate::state::load_gamedata_async(app);
}

#[tauri::command]
pub fn get_advice(state: State<'_, AppState>) -> Option<crate::sim::advice::Advice> {
    state.advice.lock().unwrap().clone()
}

/// Changes the scoring preset and recomputes the recommendation.
#[tauri::command]
pub fn set_advice_preset(app: AppHandle, preset: String) -> Result<(), String> {
    let mut s = settings::load(&app);
    s.advice_preset = Some(crate::sim::advice::Preset::parse(&preset).label_id().to_string());
    settings::save(&app, &s)?;
    let current = app.state::<AppState>().game_state.lock().unwrap().clone();
    if let Some(st) = current {
        crate::state::spawn_advice(&app, st);
    }
    Ok(())
}

#[tauri::command]
pub fn get_hud_config(app: AppHandle) -> crate::settings::HudConfig {
    crate::hud::config(&app)
}

#[tauri::command]
pub fn set_hud_config(app: AppHandle, config: crate::settings::HudConfig) -> Result<crate::settings::HudConfig, String> {
    crate::hud::set_config(&app, config)
}

/// Auto-detected install folder (for the settings placeholder).
#[tauri::command]
pub fn detect_game_dir() -> Option<String> {
    crate::gamedata::locate().map(|p| p.to_string_lossy().into_owned())
}

#[tauri::command]
pub fn start_watch(app: AppHandle) -> Result<WatchStatus, String> {
    start_watch_inner(&app)
}

#[tauri::command]
pub fn stop_watch(state: State<'_, AppState>) -> WatchStatus {
    let mut guard = state.watch.lock().unwrap();
    *guard = None;
    status_of(None)
}

#[tauri::command]
pub fn get_watch_status(state: State<'_, AppState>) -> WatchStatus {
    status_of(state.watch.lock().unwrap().as_ref())
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotResult {
    pub log_dir: String,
    pub written: Vec<String>,
    pub errors: Vec<String>,
}

/// Decodes every current persist file and writes `<stamp>_snapshot_<file>` to the log dir.
/// Useful for checking the decoder without waiting for the game to save.
#[tauri::command]
pub fn snapshot_now(app: AppHandle) -> Result<SnapshotResult, String> {
    let s = settings::load(&app);
    let dir = s.save_dir.clone().ok_or("세이브 폴더가 설정되지 않았습니다.")?;
    let log_dir = settings::resolved_log_dir(&app, &s)?;
    std::fs::create_dir_all(&log_dir).map_err(|e| e.to_string())?;
    let stamp = chrono::Local::now().format("%Y%m%d_%H%M%S_%3f");

    let mut written = vec![];
    let mut errors = vec![];
    for p in settings::list_persist_files(Path::new(dir.trim()))? {
        let name = p.file_name().unwrap().to_string_lossy().into_owned();
        match watcher::read_and_decode(&p) {
            Ok((_, v)) => {
                let out = log_dir.join(format!("{stamp}_snapshot_{name}"));
                match watcher::write_json(&out, &v) {
                    Ok(()) => written.push(name),
                    Err(e) => errors.push(format!("{name}: {e}")),
                }
            }
            Err(e) => errors.push(format!("{name}: {e}")),
        }
    }
    println!("[snapshot] {}개 저장, 실패 {}개 -> {}", written.len(), errors.len(), log_dir.display());
    for e in &errors {
        eprintln!("[snapshot]   {e}");
    }
    Ok(SnapshotResult { log_dir: log_dir.to_string_lossy().into_owned(), written, errors })
}

#[tauri::command]
pub fn open_log_dir(app: AppHandle) -> Result<(), String> {
    let s = settings::load(&app);
    let dir = settings::resolved_log_dir(&app, &s)?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    app.opener()
        .open_path(dir.to_string_lossy(), None::<&str>)
        .map_err(|e| e.to_string())
}

/// Opens a file from the log folder with the default app (only files inside the log dir).
#[tauri::command]
pub fn open_log_file(app: AppHandle, path: String) -> Result<(), String> {
    let s = settings::load(&app);
    let dir = settings::resolved_log_dir(&app, &s)?;
    let p = PathBuf::from(&path);
    let inside = match (p.canonicalize(), dir.canonicalize()) {
        (Ok(f), Ok(d)) => f.starts_with(d),
        _ => false,
    };
    if !inside {
        return Err("로그 폴더 밖의 파일은 열 수 없습니다.".into());
    }
    app.opener().open_path(path, None::<&str>).map_err(|e| e.to_string())
}

pub fn apply_click_through(app: &AppHandle, enabled: bool) -> Result<bool, String> {
    let win = app.get_webview_window("main").ok_or("main 창이 없습니다.")?;
    win.set_ignore_cursor_events(enabled).map_err(|e| e.to_string())?;
    app.state::<AppState>()
        .click_through
        .store(enabled, std::sync::atomic::Ordering::SeqCst);
    let _ = app.emit(EVENT_CLICK_THROUGH, enabled);
    println!("[overlay] 클릭 통과 {}", if enabled { "ON" } else { "OFF" });
    Ok(enabled)
}

pub fn toggle_click_through(app: &AppHandle) {
    let cur = app
        .state::<AppState>()
        .click_through
        .load(std::sync::atomic::Ordering::SeqCst);
    if let Err(e) = apply_click_through(app, !cur) {
        eprintln!("[overlay] 클릭 통과 전환 실패: {e}");
    }
}

#[tauri::command]
pub fn set_click_through(app: AppHandle, enabled: bool) -> Result<bool, String> {
    apply_click_through(&app, enabled)
}

#[tauri::command]
pub fn get_click_through(state: State<'_, AppState>) -> bool {
    state.click_through.load(std::sync::atomic::Ordering::SeqCst)
}
