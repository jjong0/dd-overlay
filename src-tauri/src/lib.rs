mod commands;
mod diff;
pub mod dson;
mod hud;
pub mod gamedata;
mod model;
mod settings;
mod sim;
mod state;
mod town;
mod town_extra;
mod watcher;

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, RwLock};

pub struct AppState {
    pub watch: Mutex<Option<watcher::WatchHandle>>,
    pub click_through: AtomicBool,
    /// Latest decoded saves (shared with the watcher thread).
    pub saves: Arc<Mutex<state::SaveStore>>,
    pub gamedata: RwLock<Option<Arc<gamedata::GameData>>>,
    pub gamedata_status: Mutex<state::GameDataStatus>,
    pub game_state: Mutex<Option<model::GameState>>,
    pub advice: Mutex<Option<sim::advice::Advice>>,
    /// Bumped per recommendation request; stale background results are dropped.
    pub advice_gen: std::sync::atomic::AtomicU64,
    /// Turn tracking across saves of the current battle
    pub battle_track: Mutex<Option<model::raid::BattleTrack>>,
    pub hud_enabled: AtomicBool,
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .manage(AppState {
            watch: Mutex::new(None),
            click_through: AtomicBool::new(false),
            saves: Arc::new(Mutex::new(Default::default())),
            gamedata: RwLock::new(None),
            gamedata_status: Mutex::new(Default::default()),
            game_state: Mutex::new(None),
            advice: Mutex::new(None),
            advice_gen: Default::default(),
            battle_track: Mutex::new(None),
            hud_enabled: AtomicBool::new(true),
        })
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            #[cfg(desktop)]
            {
                use tauri_plugin_global_shortcut::{
                    Code, GlobalShortcutExt, Shortcut, ShortcutState,
                };
                let f8 = Shortcut::new(None, Code::F8);
                let f9 = Shortcut::new(None, Code::F9);
                let (f8_id, f9_id) = (f8.id(), f9.id());
                app.handle().plugin(
                    tauri_plugin_global_shortcut::Builder::new()
                        .with_handler(move |app, shortcut, event| {
                            if event.state() != ShortcutState::Pressed {
                                return;
                            }
                            if shortcut.id() == f8_id {
                                commands::toggle_click_through(app);
                            } else if shortcut.id() == f9_id {
                                hud::toggle(app);
                            }
                        })
                        .build(),
                )?;
                for (name, sc) in [("F8", f8), ("F9", f9)] {
                    if let Err(e) = app.global_shortcut().register(sc) {
                        // Another program may already own the key; the app still works without it.
                        eprintln!("[overlay] {name} 전역 단축키 등록 실패: {e}");
                    }
                }
            }

            // In-game HUD over the game window
            {
                let cfg = hud::config(app.handle());
                use tauri::Manager;
                app.state::<AppState>().hud_enabled.store(cfg.enabled, std::sync::atomic::Ordering::SeqCst);
                if let Err(e) = hud::create(app.handle()) {
                    eprintln!("[hud] 창 생성 실패: {e}");
                } else {
                    hud::start_tracker(app.handle().clone());
                }
            }

            // Game data loads in the background; the state is rebuilt when it's ready.
            state::load_gamedata_async(app.handle().clone());

            let s = settings::load(app.handle());
            if s.auto_start && s.save_dir.is_some() {
                if let Err(e) = commands::start_watch_inner(app.handle()) {
                    eprintln!("[watch] 자동 시작 실패: {e}");
                }
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_settings,
            commands::save_settings,
            commands::check_save_dir,
            commands::detect_save_dirs,
            commands::start_watch,
            commands::stop_watch,
            commands::get_watch_status,
            commands::snapshot_now,
            commands::open_log_dir,
            commands::open_log_file,
            commands::set_click_through,
            commands::get_click_through,
            commands::get_game_state,
            commands::get_gamedata_status,
            commands::reload_gamedata,
            commands::detect_game_dir,
            commands::get_advice,
            commands::set_advice_preset,
            commands::get_hud_config,
            commands::set_hud_config,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
