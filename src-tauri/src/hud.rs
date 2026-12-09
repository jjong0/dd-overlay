//! In-game HUD: a transparent, click-through, non-activating window kept
//! exactly over the Darkest Dungeon window (borderless/windowed mode).
//! It is shown only while the game (or this app) is the foreground window.

use std::sync::atomic::Ordering;
use std::time::Duration;

use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};

use crate::AppState;
use crate::settings::{self, HudConfig};

pub const LABEL: &str = "hud";
pub const EVENT_HUD_CONFIG: &str = "hud-config";

/// Creates the (hidden) HUD window. The page knows it is the HUD through
/// `window.__DD_HUD__`.
pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let w = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("index.html".into()))
        .title("DD Overlay HUD")
        .initialization_script("window.__DD_HUD__ = true;")
        .transparent(true)
        .decorations(false)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        .focused(false)
        .visible(false)
        .inner_size(800.0, 450.0)
        .build()?;
    w.set_ignore_cursor_events(true)?;
    #[cfg(windows)]
    if let Ok(h) = w.hwnd() {
        win::make_passive(h.0 as isize);
    }
    Ok(())
}

pub fn config(app: &AppHandle) -> HudConfig {
    settings::load(app).hud
}

pub fn set_config(app: &AppHandle, cfg: HudConfig) -> Result<HudConfig, String> {
    let mut s = settings::load(app);
    s.hud = cfg.clone();
    settings::save(app, &s)?;
    app.state::<AppState>().hud_enabled.store(cfg.enabled, Ordering::SeqCst);
    let _ = app.emit(EVENT_HUD_CONFIG, cfg.clone());
    Ok(cfg)
}

pub fn toggle(app: &AppHandle) {
    let mut cfg = config(app);
    cfg.enabled = !cfg.enabled;
    println!("[hud] {}", if cfg.enabled { "켜짐" } else { "꺼짐" });
    if let Err(e) = set_config(app, cfg) {
        eprintln!("[hud] 설정 저장 실패: {e}");
    }
}

/// Background loop that follows the game window.
pub fn start_tracker(app: AppHandle) {
    std::thread::Builder::new()
        .name("hud-tracker".into())
        .spawn(move || {
            #[cfg(windows)]
            win::track(app);
            #[cfg(not(windows))]
            let _ = app;
        })
        .ok();
}

#[cfg(windows)]
mod win {
    use super::*;
    use windows_sys::Win32::Foundation::{BOOL, CloseHandle, HWND, LPARAM, POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    fn hwnd(v: isize) -> HWND {
        v as HWND
    }

    /// Never take focus or appear in Alt-Tab.
    pub fn make_passive(h: isize) {
        unsafe {
            let ex = GetWindowLongPtrW(hwnd(h), GWL_EXSTYLE);
            SetWindowLongPtrW(hwnd(h), GWL_EXSTYLE, ex | (WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT) as isize);
        }
    }

    fn process_name(h: HWND) -> Option<String> {
        unsafe {
            let mut pid = 0u32;
            GetWindowThreadProcessId(h, &mut pid);
            if pid == 0 {
                return None;
            }
            let proc = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if proc.is_null() {
                return None;
            }
            let mut buf = [0u16; 512];
            let mut len = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(proc, 0, buf.as_mut_ptr(), &mut len);
            CloseHandle(proc);
            (ok != 0).then(|| String::from_utf16_lossy(&buf[..len as usize]))
        }
    }

    unsafe extern "system" fn enum_cb(h: HWND, lparam: LPARAM) -> BOOL {
        unsafe {
            let found = lparam as *mut isize;
            if IsWindowVisible(h) == 0 || GetWindow(h, GW_OWNER) as isize != 0 {
                return 1;
            }
            if process_name(h).is_some_and(|p| p.to_ascii_lowercase().ends_with("\\darkest.exe")) {
                *found = h as isize;
                return 0;
            }
        }
        1
    }

    /// The game's top-level window, if running.
    fn find_game() -> Option<isize> {
        let mut found: isize = 0;
        unsafe {
            EnumWindows(Some(enum_cb), &mut found as *mut isize as LPARAM);
        }
        (found != 0).then_some(found)
    }

    /// Client area of `h` in screen pixels: (x, y, w, h).
    fn client_rect(h: isize) -> Option<(i32, i32, i32, i32)> {
        unsafe {
            let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            if GetClientRect(hwnd(h), &mut r) == 0 {
                return None;
            }
            let mut p = POINT { x: 0, y: 0 };
            ClientToScreen(hwnd(h), &mut p);
            let (w, hh) = (r.right - r.left, r.bottom - r.top);
            (w > 100 && hh > 100).then_some((p.x, p.y, w, hh))
        }
    }

    pub fn track(app: AppHandle) {
        let mut game: Option<isize> = None;
        let mut last_find = std::time::Instant::now() - Duration::from_secs(10);
        let mut shown_rect: Option<(i32, i32, i32, i32)> = None;
        loop {
            std::thread::sleep(Duration::from_millis(300));
            let Some(hud) = app.get_webview_window(LABEL).and_then(|w| w.hwnd().ok()).map(|h| h.0 as isize) else { continue };
            let main = app.get_webview_window("main").and_then(|w| w.hwnd().ok()).map(|h| h.0 as isize).unwrap_or(0);

            if game.is_some_and(|g| unsafe { IsWindow(hwnd(g)) } == 0) {
                game = None;
            }
            if game.is_none() && last_find.elapsed() >= Duration::from_secs(2) {
                last_find = std::time::Instant::now();
                game = find_game();
                if let Some(g) = game {
                    println!("[hud] 게임 창 발견 (0x{g:X})");
                }
            }

            let enabled = app.state::<AppState>().hud_enabled.load(Ordering::SeqCst);
            let fg = unsafe { GetForegroundWindow() } as isize;
            let target = game.filter(|g| {
                enabled && unsafe { IsIconic(hwnd(*g)) } == 0 && (fg == *g || fg == main || fg == hud)
            });
            match target.and_then(client_rect) {
                Some(rect) => {
                    if shown_rect != Some(rect) {
                        unsafe {
                            SetWindowPos(hwnd(hud), HWND_TOPMOST, rect.0, rect.1, rect.2, rect.3, SWP_NOACTIVATE | SWP_SHOWWINDOW);
                        }
                        shown_rect = Some(rect);
                    }
                }
                None => {
                    if shown_rect.is_some() {
                        unsafe {
                            ShowWindow(hwnd(hud), SW_HIDE);
                        }
                        shown_rect = None;
                    }
                }
            }
        }
    }
}
