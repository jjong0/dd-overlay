import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  DirCheck,
  HudConfig,
  SaveChangeEvent,
  Settings,
  SettingsView,
  SnapshotResult,
  WatchStatus,
} from "./types";
import type { Advice, GameDataStatus, GameState, Preset, StateUpdate } from "./model";

export const api = {
  getSettings: () => invoke<SettingsView>("get_settings"),
  saveSettings: (settings: Settings) => invoke<SettingsView>("save_settings", { settings }),
  checkSaveDir: (path: string) => invoke<DirCheck>("check_save_dir", { path }),
  detectSaveDirs: () => invoke<string[]>("detect_save_dirs"),
  startWatch: () => invoke<WatchStatus>("start_watch"),
  stopWatch: () => invoke<WatchStatus>("stop_watch"),
  getWatchStatus: () => invoke<WatchStatus>("get_watch_status"),
  snapshotNow: () => invoke<SnapshotResult>("snapshot_now"),
  openLogDir: () => invoke<void>("open_log_dir"),
  openLogFile: (path: string) => invoke<void>("open_log_file", { path }),
  setClickThrough: (enabled: boolean) => invoke<boolean>("set_click_through", { enabled }),
  getClickThrough: () => invoke<boolean>("get_click_through"),
  getGameState: () => invoke<GameState | null>("get_game_state"),
  getGamedataStatus: () => invoke<GameDataStatus>("get_gamedata_status"),
  reloadGamedata: () => invoke<void>("reload_gamedata"),
  detectGameDir: () => invoke<string | null>("detect_game_dir"),
  getAdvice: () => invoke<Advice | null>("get_advice"),
  getHudConfig: () => invoke<HudConfig>("get_hud_config"),
  setHudConfig: (config: HudConfig) => invoke<HudConfig>("set_hud_config", { config }),
  setAdvicePreset: (preset: Preset) => invoke<void>("set_advice_preset", { preset }),
};

export function onAdviceUpdated(cb: (a: Advice | null) => void): Promise<UnlistenFn> {
  return listen<Advice | null>("advice-updated", (ev) => cb(ev.payload));
}

export function onStateUpdated(cb: (u: StateUpdate) => void): Promise<UnlistenFn> {
  return listen<StateUpdate>("state-updated", (ev) => cb(ev.payload));
}

export function onGamedataStatus(cb: (s: GameDataStatus) => void): Promise<UnlistenFn> {
  return listen<GameDataStatus>("gamedata-status", (ev) => cb(ev.payload));
}

export function onSaveChanged(cb: (e: SaveChangeEvent) => void): Promise<UnlistenFn> {
  return listen<SaveChangeEvent>("save-changed", (ev) => cb(ev.payload));
}

export function onClickThroughChanged(cb: (enabled: boolean) => void): Promise<UnlistenFn> {
  return listen<boolean>("click-through-changed", (ev) => cb(ev.payload));
}

export function errMsg(e: unknown): string {
  return typeof e === "string" ? e : e instanceof Error ? e.message : JSON.stringify(e);
}
