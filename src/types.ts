// Mirrors the serde DTOs in src-tauri/src (camelCase).

export interface Settings {
  saveDir: string | null;
  logDir: string | null;
  autoStart: boolean;
  gameDir: string | null;
}

export interface HudConfig {
  enabled: boolean;
  offsetX: number;
  offsetY: number;
  spread: number;
  calibrate: boolean;
}

export interface SettingsView extends Settings {
  effectiveLogDir: string;
  defaultLogDir: string;
}

export interface DirCheck {
  ok: boolean;
  message: string;
  files: string[];
}

export interface WatchStatus {
  running: boolean;
  dir: string | null;
  logDir: string | null;
  baselineFiles: number;
  baselineErrors: string[];
}

export interface SnapshotResult {
  logDir: string;
  written: string[];
  errors: string[];
}

export type ChangeKind = "added" | "removed" | "changed";

export interface ChangePreview {
  path: string;
  kind: ChangeKind;
  old: string | null;
  new: string | null;
}

export interface SaveChangeEvent {
  id: number;
  time: string;
  file: string;
  logPath: string | null;
  diffPath: string | null;
  counts: { added: number; removed: number; changed: number };
  total: number;
  entries: ChangePreview[];
  initial: boolean;
  error: string | null;
  summary: string[];
}
