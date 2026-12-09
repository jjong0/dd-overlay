//! Watches a DD1 profile folder; on every `persist.*.json` change it decodes the
//! save, writes `logs/<timestamp>_<file>.json`, diffs against the previous version
//! and reports the summary to the console and the UI (`save-changed` event).

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, Emitter};

use crate::diff::{self, ChangePreview, Counts};
use crate::dson;
use crate::settings::{is_persist_file, list_persist_files};
use crate::state::{self, SaveStore, Snapshot};

/// Quiet period after the last FS event before a file is processed
/// (the game writes several times per save).
const DEBOUNCE: Duration = Duration::from_millis(600);
/// Max change entries sent to the UI per event (full list is in the diff file).
const MAX_UI_ENTRIES: usize = 300;
/// Max change lines printed to the console per event.
const MAX_CONSOLE_LINES: usize = 25;

pub const EVENT_SAVE_CHANGED: &str = "save-changed";

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveChangeEvent {
    pub id: u64,
    pub time: String,
    pub file: String,
    pub log_path: Option<String>,
    pub diff_path: Option<String>,
    pub counts: Counts,
    pub total: usize,
    pub entries: Vec<ChangePreview>,
    /// True when there was no previous version to diff against.
    pub initial: bool,
    pub error: Option<String>,
    /// Human-readable changes derived from the game state (e.g. "레이널드 스트레스 28 → 40").
    pub summary: Vec<String>,
}

/// Dropping this stops the watcher (the worker thread exits when the
/// notify callback — and with it the channel sender — is dropped).
pub struct WatchHandle {
    _watcher: RecommendedWatcher,
    pub dir: PathBuf,
    pub log_dir: PathBuf,
    pub baseline_files: usize,
    pub baseline_errors: Vec<String>,
}

pub fn start(
    app: AppHandle,
    dir: PathBuf,
    log_dir: PathBuf,
    store: Arc<Mutex<SaveStore>>,
) -> Result<WatchHandle, String> {
    std::fs::create_dir_all(&log_dir).map_err(|e| format!("로그 폴더 생성 실패 {}: {e}", log_dir.display()))?;

    // Baseline: current contents of every persist file (the folder may be
    // missing right after the player deleted the profile).
    let mut baseline: SaveStore = HashMap::new();
    let mut baseline_errors = Vec::new();
    for p in list_persist_files(&dir).unwrap_or_default() {
        let name = file_name(&p);
        match read_and_decode(&p) {
            Ok((bytes, value)) => {
                baseline.insert(name, Snapshot { raw_hash: hash(&bytes), value });
            }
            Err(e) => {
                eprintln!("[watch] 기준본 디코딩 실패 {name}: {e}");
                baseline_errors.push(format!("{name}: {e}"));
            }
        }
    }
    let baseline_files = baseline.len();
    *store.lock().unwrap() = baseline;

    let (tx, rx) = mpsc::channel::<notify::Result<notify::Event>>();
    let mut watcher = notify::recommended_watcher(move |res| {
        let _ = tx.send(res);
    })
    .map_err(|e| e.to_string())?;
    // Watch the parent ("remote") recursively: on Windows a watch on the profile
    // folder itself dies when the folder is deleted and recreated (new game).
    let watch_root = dir.parent().filter(|p| p.is_dir()).unwrap_or(&dir).to_path_buf();
    watcher
        .watch(&watch_root, RecursiveMode::Recursive)
        .map_err(|e| format!("감시 시작 실패 {}: {e}", watch_root.display()))?;

    println!(
        "[watch] 감시 시작: {} (기준본 {}개) -> 로그: {}",
        dir.display(),
        baseline_files,
        log_dir.display()
    );

    let worker_log_dir = log_dir.clone();
    let worker_dir = dir.clone();
    std::thread::Builder::new()
        .name("save-watcher".into())
        .spawn(move || worker(app, rx, store, worker_dir, worker_log_dir))
        .map_err(|e| e.to_string())?;

    Ok(WatchHandle { _watcher: watcher, dir, log_dir, baseline_files, baseline_errors })
}

fn worker(
    app: AppHandle,
    rx: mpsc::Receiver<notify::Result<notify::Event>>,
    store: Arc<Mutex<SaveStore>>,
    dir: PathBuf,
    log_dir: PathBuf,
) {
    let mut pending: HashMap<PathBuf, Instant> = HashMap::new();
    let in_profile = |p: &Path| p.parent().is_some_and(|d| same_path(d, &dir)) && is_persist_file(p);
    // Polling fallback: (modified time, size) per file from the last scan.
    let mut seen: HashMap<String, (Option<std::time::SystemTime>, u64)> = scan(&dir);
    let mut last_poll = Instant::now();
    loop {
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(Ok(ev)) => {
                if !matches!(ev.kind, EventKind::Access(_)) {
                    for p in ev.paths {
                        if in_profile(&p) {
                            pending.insert(p, Instant::now());
                        }
                    }
                }
            }
            Ok(Err(e)) => eprintln!("[watch] notify 오류: {e}"),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }

        // Every few seconds compare the folder listing, in case events were lost.
        if last_poll.elapsed() >= POLL_INTERVAL {
            last_poll = Instant::now();
            let now_seen = scan(&dir);
            for (name, meta) in &now_seen {
                if seen.get(name) != Some(meta) {
                    pending.entry(dir.join(name)).or_insert_with(Instant::now);
                }
            }
            for name in seen.keys() {
                if !now_seen.contains_key(name) {
                    pending.entry(dir.join(name)).or_insert_with(Instant::now);
                }
            }
            seen = now_seen;
        }

        let now = Instant::now();
        let ready: Vec<PathBuf> = pending
            .iter()
            .filter(|(_, t)| now.duration_since(**t) >= DEBOUNCE)
            .map(|(p, _)| p.clone())
            .collect();
        for p in ready {
            pending.remove(&p);
            if p.is_file() {
                process(&app, &p, &store, &log_dir);
            } else {
                removed(&app, &p, &store);
            }
        }
    }
    println!("[watch] 감시 중지");
}

const POLL_INTERVAL: Duration = Duration::from_secs(3);

fn same_path(a: &Path, b: &Path) -> bool {
    let norm = |p: &Path| p.to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_lowercase();
    norm(a) == norm(b)
}

fn scan(dir: &Path) -> HashMap<String, (Option<std::time::SystemTime>, u64)> {
    list_persist_files(dir)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|p| {
            let m = std::fs::metadata(&p).ok()?;
            Some((file_name(&p), (m.modified().ok(), m.len())))
        })
        .collect()
}

/// A save file disappeared (profile deleted / new game): forget it.
fn removed(app: &AppHandle, path: &Path, store: &Mutex<SaveStore>) {
    let fname = file_name(path);
    let had = store.lock().unwrap().remove(&fname).is_some();
    if had {
        let time = chrono::Local::now().format("%H:%M:%S").to_string();
        println!("[watch] {time} {fname}: 삭제됨");
        let summary = state::rebuild(app, false);
        emit(app, SaveChangeEvent {
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            time,
            file: fname,
            log_path: None,
            diff_path: None,
            counts: Counts::default(),
            total: 0,
            entries: vec![],
            initial: false,
            error: Some("세이브 파일이 삭제되었습니다".into()),
            summary,
        });
    }
}

fn process(app: &AppHandle, path: &Path, store: &Mutex<SaveStore>, log_dir: &Path) {
    let fname = file_name(path);
    let now = chrono::Local::now();
    let time = now.format("%H:%M:%S").to_string();
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);

    let (bytes, value) = match read_and_decode(path) {
        Ok(x) => x,
        Err(e) => {
            eprintln!("[watch] {time} {fname}: 디코딩 실패: {e}");
            emit(app, SaveChangeEvent {
                id,
                time,
                file: fname,
                log_path: None,
                diff_path: None,
                counts: Counts::default(),
                total: 0,
                entries: vec![],
                initial: false,
                error: Some(e),
                summary: vec![],
            });
            return;
        }
    };

    let raw_hash = hash(&bytes);
    // Diff against the stored previous version, then replace it. The lock is
    // released before rebuilding the game state.
    let prev = {
        let mut saves = store.lock().unwrap();
        if saves.get(&fname).is_some_and(|s| s.raw_hash == raw_hash) {
            println!("[watch] {time} {fname}: 바이트 동일, 건너뜀");
            return;
        }
        saves.insert(fname.clone(), Snapshot { raw_hash, value: value.clone() })
    };

    let stamp = now.format("%Y%m%d_%H%M%S_%3f");
    let stem = fname.strip_suffix(".json").unwrap_or(&fname);
    let log_path = log_dir.join(format!("{stamp}_{fname}"));
    let mut error = None;
    if let Err(e) = write_json(&log_path, &value) {
        error = Some(format!("로그 저장 실패: {e}"));
    }

    let (changes, initial) = match &prev {
        Some(prev) => (diff::diff(&prev.value, &value), false),
        None => (Vec::new(), true),
    };
    let gd = state::gamedata(app);
    let names = gd.as_deref().map(|g| &g.names);
    let counts = diff::counts(&changes);

    let diff_path = if changes.is_empty() {
        None
    } else {
        let p = log_dir.join(format!("{stamp}_{stem}.diff.json"));
        match serde_json::to_value(&changes).map_err(|e| e.to_string()).and_then(|v| write_json(&p, &v)) {
            Ok(()) => Some(p),
            Err(e) => {
                error.get_or_insert(format!("diff 저장 실패: {e}"));
                None
            }
        }
    };

    // Console summary
    if initial {
        println!("[watch] {time} {fname}: 새 파일 (비교 대상 없음) -> {}", log_path.display());
    } else {
        println!(
            "[watch] {time} {fname}: 변경 {}건 (+{} -{} ~{}) -> {}",
            changes.len(),
            counts.added,
            counts.removed,
            counts.changed,
            log_path.display()
        );
        for ch in changes.iter().take(MAX_CONSOLE_LINES) {
            let pv = diff::preview(ch, 60, names);
            let path = diff::compact_path(&pv.path);
            match ch.kind {
                diff::Kind::Added => println!("    + {path} = {}", pv.new.unwrap_or_default()),
                diff::Kind::Removed => println!("    - {path} (was {})", pv.old.unwrap_or_default()),
                diff::Kind::Changed => println!(
                    "    ~ {path}: {} -> {}",
                    pv.old.unwrap_or_default(),
                    pv.new.unwrap_or_default()
                ),
            }
        }
        if changes.len() > MAX_CONSOLE_LINES {
            println!("    … +{}건 더", changes.len() - MAX_CONSOLE_LINES);
        }
    }

    // Game-state level summary ("레이널드 스트레스 28 → 40")
    let summary = state::rebuild(app, true);
    for line in &summary {
        println!("    ▶ {line}");
    }

    emit(app, SaveChangeEvent {
        id,
        time,
        file: fname,
        log_path: Some(log_path.to_string_lossy().into_owned()),
        diff_path: diff_path.map(|p| p.to_string_lossy().into_owned()),
        counts,
        total: changes.len(),
        entries: changes.iter().take(MAX_UI_ENTRIES).map(|c| diff::preview(c, 80, names)).collect(),
        initial,
        error,
        summary,
    });
}

fn emit(app: &AppHandle, ev: SaveChangeEvent) {
    if let Err(e) = app.emit(EVENT_SAVE_CHANGED, ev) {
        eprintln!("[watch] 이벤트 전송 실패: {e}");
    }
}

/// Reads and decodes a file, retrying briefly in case the game is mid-write.
pub fn read_and_decode(path: &Path) -> Result<(Vec<u8>, Value), String> {
    let mut last_err = String::new();
    for attempt in 0..5 {
        if attempt > 0 {
            std::thread::sleep(Duration::from_millis(200));
        }
        match std::fs::read(path) {
            Ok(bytes) => match dson::decode(&bytes) {
                Ok(v) => return Ok((bytes, v)),
                Err(e) => last_err = e.to_string(),
            },
            Err(e) => last_err = e.to_string(),
        }
    }
    Err(last_err)
}

pub fn write_json(path: &Path, v: &Value) -> Result<(), String> {
    let text = serde_json::to_string_pretty(v).map_err(|e| e.to_string())?;
    std::fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))
}

fn file_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

fn hash(b: &[u8]) -> u64 {
    let mut h = DefaultHasher::new();
    b.hash(&mut h);
    h.finish()
}
