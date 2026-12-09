//! Shared runtime state: latest decoded saves, loaded game data and the derived
//! `GameState`. Rebuilt whenever a save changes or game data (re)loads.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager};

use crate::AppState;
use crate::gamedata::{self, GameData, GameDataInfo};
use crate::model::{self, GameState, summary};
use crate::settings;

pub const EVENT_STATE_UPDATED: &str = "state-updated";
pub const EVENT_GAMEDATA_STATUS: &str = "gamedata-status";

/// Latest decoded contents of one save file.
pub struct Snapshot {
    pub raw_hash: u64,
    pub value: Value,
}

pub type SaveStore = HashMap<String, Snapshot>;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StateUpdate {
    pub state: GameState,
    /// Human-readable changes since the previous state (empty on full reloads).
    pub summary: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameDataStatus {
    /// "loading" | "ready" | "error" | "missing"
    pub state: String,
    pub info: Option<GameDataInfo>,
    pub error: Option<String>,
}

pub fn gamedata(app: &AppHandle) -> Option<Arc<GameData>> {
    app.state::<AppState>().gamedata.read().unwrap().clone()
}

/// Rebuilds the GameState from the current saves. With `summarize`, returns the
/// human-readable diff against the previous state.
pub fn rebuild(app: &AppHandle, summarize: bool) -> Vec<String> {
    let st = app.state::<AppState>();
    let gd = gamedata(app);
    let new_state = {
        let saves = st.saves.lock().unwrap();
        if saves.is_empty() {
            // Profile wiped (new game): clear everything that was derived from it.
            drop(saves);
            *st.game_state.lock().unwrap() = None;
            let empty = GameState { gamedata_loaded: gd.is_some(), ..Default::default() };
            spawn_advice(app, empty.clone());
            let _ = app.emit(EVENT_STATE_UPDATED, StateUpdate { state: empty, summary: Vec::new() });
            return Vec::new();
        }
        model::build(&|f| saves.get(f).map(|s| &s.value), gd.as_deref())
    };
    let mut new_state = new_state;
    apply_turn_tracking(app, &mut new_state);

    let summary = {
        let mut cur = st.game_state.lock().unwrap();
        let lines = match (&*cur, summarize) {
            (Some(old), true) => summary::summarize(old, &new_state),
            _ => Vec::new(),
        };
        *cur = Some(new_state.clone());
        lines
    };

    spawn_advice(app, new_state.clone());
    let _ = app.emit(EVENT_STATE_UPDATED, StateUpdate { state: new_state, summary: summary.clone() });
    summary
}

/// Corrects the next actor using the previous save of the same battle (see
/// `model::raid::track_turn`).
fn apply_turn_tracking(app: &AppHandle, state: &mut GameState) {
    let st = app.state::<AppState>();
    let mut track = st.battle_track.lock().unwrap();
    match state.raid.as_mut().and_then(|r| r.battle.as_mut()) {
        Some(battle) => {
            let (t, next) = model::raid::track_turn(track.as_ref(), battle);
            battle.next_turn = next;
            *track = Some(t);
        }
        None => *track = None,
    }
}

pub const EVENT_ADVICE_UPDATED: &str = "advice-updated";

/// Computes a recommendation in the background (battle only). A newer request
/// supersedes older ones: their results are discarded.
pub fn spawn_advice(app: &AppHandle, state: GameState) {
    let st = app.state::<AppState>();
    let generation = st.advice_gen.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
    let gd = gamedata(app);
    let (Some(gd), true) = (gd, state.combat.is_some()) else {
        *st.advice.lock().unwrap() = None;
        let _ = app.emit(EVENT_ADVICE_UPDATED, Option::<crate::sim::advice::Advice>::None);
        return;
    };
    let preset = crate::sim::advice::Preset::parse(settings::load(app).advice_preset.as_deref().unwrap_or("safe"));
    let app = app.clone();
    std::thread::spawn(move || {
        let advice = crate::sim::advice::recommend(&state, &gd, preset, 0x5EED);
        let st = app.state::<AppState>();
        if st.advice_gen.load(std::sync::atomic::Ordering::SeqCst) != generation {
            return; // superseded
        }
        if let Some(a) = &advice {
            if let Some(best) = a.candidates.first() {
                println!(
                    "[advice] {}R {}: {} (승 {:.0}%, 사망 {:.0}%, {}회×{}개, {}ms)",
                    a.round,
                    a.actor_name.clone().unwrap_or_default(),
                    best.label,
                    best.metrics.win * 100.0,
                    best.metrics.death * 100.0,
                    a.sims_per_candidate,
                    a.candidates.len(),
                    a.elapsed_ms
                );
            }
        }
        *st.advice.lock().unwrap() = advice.clone();
        let _ = app.emit(EVENT_ADVICE_UPDATED, advice);
    });
}

fn set_status(app: &AppHandle, s: GameDataStatus) {
    *app.state::<AppState>().gamedata_status.lock().unwrap() = s.clone();
    let _ = app.emit(EVENT_GAMEDATA_STATUS, s);
}

/// Loads game data on a background thread, then rebuilds the state.
pub fn load_gamedata_async(app: AppHandle) {
    std::thread::spawn(move || {
        let s = settings::load(&app);
        let root: Option<PathBuf> = match s.game_dir.as_deref().map(str::trim) {
            Some(d) if !d.is_empty() => Some(PathBuf::from(d)),
            _ => gamedata::locate(),
        };
        let Some(root) = root else {
            println!("[gamedata] 설치 폴더를 찾지 못했습니다. 설정에서 지정하세요.");
            set_status(&app, GameDataStatus {
                state: "missing".into(),
                info: None,
                error: Some("다키스트 던전 설치 폴더를 찾지 못했습니다. 설정에서 지정하세요.".into()),
            });
            return;
        };

        set_status(&app, GameDataStatus { state: "loading".into(), info: None, error: None });
        match GameData::load(&root) {
            Ok(gd) => {
                let info = gd.info();
                println!(
                    "[gamedata] 로드 완료 ({} ms): {} — 직업 {}, 기벽 {}, 장신구 {}, 버프 {}, 문자열 {}, 해시 이름 {}",
                    info.load_ms, info.root, info.hero_classes, info.quirks, info.trinkets, info.buffs, info.strings, info.names
                );
                for w in &info.warnings {
                    eprintln!("[gamedata]   경고: {w}");
                }
                *app.state::<AppState>().gamedata.write().unwrap() = Some(Arc::new(gd));
                set_status(&app, GameDataStatus { state: "ready".into(), info: Some(info), error: None });
                rebuild(&app, false);
            }
            Err(e) => {
                eprintln!("[gamedata] 로드 실패: {e}");
                set_status(&app, GameDataStatus { state: "error".into(), info: None, error: Some(e) });
            }
        }
    });
}
