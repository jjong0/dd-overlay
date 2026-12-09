import { useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { api, errMsg } from "../api";
import type { DirCheck, SettingsView, WatchStatus } from "../types";
import type { GameDataStatus } from "../model";
import { HudSettings } from "./HudSettings";

interface Props {
  settings: SettingsView;
  status: WatchStatus;
  gamedata: GameDataStatus;
  onSettings: (s: SettingsView) => void;
  onStatus: (s: WatchStatus) => void;
}

function GamedataHint({ s }: { s: GameDataStatus }) {
  switch (s.state) {
    case "loading":
      return <div className="hint">게임 데이터 로드 중…</div>;
    case "ready":
      return (
        <div className="hint ok">
          로드됨 ({s.info?.loadMs}ms): 직업 {s.info?.heroClasses}, 기벽 {s.info?.quirks}, 장신구 {s.info?.trinkets}, 버프{" "}
          {s.info?.buffs}, 문자열 {s.info?.strings}
          {s.info && s.info.warnings.length > 0 && <span className="err"> · 경고 {s.info.warnings.length}건</span>}
        </div>
      );
    case "error":
    case "missing":
      return <div className="hint err">{s.error}</div>;
    default:
      return <div className="hint">비워두면 Steam 라이브러리에서 자동으로 찾습니다.</div>;
  }
}

export function SettingsPanel({ settings, status, gamedata, onSettings, onStatus }: Props) {
  const [saveDir, setSaveDir] = useState(settings.saveDir ?? "");
  const [logDir, setLogDir] = useState(settings.logDir ?? "");
  const [gameDir, setGameDir] = useState(settings.gameDir ?? "");
  const [detectedGameDir, setDetectedGameDir] = useState<string | null>(null);
  const [autoStart, setAutoStart] = useState(settings.autoStart);

  useEffect(() => {
    api.detectGameDir().then(setDetectedGameDir).catch(() => {});
  }, []);
  const [check, setCheck] = useState<DirCheck | null>(null);
  const [candidates, setCandidates] = useState<string[] | null>(null);
  const [message, setMessage] = useState<{ text: string; error?: boolean } | null>(null);
  const [busy, setBusy] = useState(false);

  // Validate the save folder as the user types.
  useEffect(() => {
    if (!saveDir.trim()) {
      setCheck(null);
      return;
    }
    const t = setTimeout(() => {
      api.checkSaveDir(saveDir).then(setCheck).catch(() => setCheck(null));
    }, 250);
    return () => clearTimeout(t);
  }, [saveDir]);

  const gameDirDirty = gameDir.trim() !== (settings.gameDir ?? "");
  const dirty =
    saveDir.trim() !== (settings.saveDir ?? "") ||
    logDir.trim() !== (settings.logDir ?? "") ||
    gameDirDirty ||
    autoStart !== settings.autoStart;

  async function run(label: string, fn: () => Promise<string | void>) {
    setBusy(true);
    setMessage(null);
    try {
      const text = await fn();
      if (text) setMessage({ text });
    } catch (e) {
      setMessage({ text: `${label} 실패: ${errMsg(e)}`, error: true });
    } finally {
      setBusy(false);
    }
  }

  const save = async () => {
    const reloadGame = gameDirDirty;
    const s = await api.saveSettings({ saveDir: saveDir || null, logDir: logDir || null, gameDir: gameDir || null, autoStart });
    onSettings(s);
    if (reloadGame) await api.reloadGamedata();
    return s;
  };

  const browse = async (setter: (v: string) => void, current: string) => {
    const picked = await open({ directory: true, defaultPath: current || undefined });
    if (typeof picked === "string") setter(picked);
  };

  return (
    <div className="panel settings">
      <section>
        <label>세이브 폴더 (profile_N)</label>
        <div className="row">
          <input
            value={saveDir}
            onChange={(e) => setSaveDir(e.target.value)}
            placeholder="…\Steam\userdata\<id>\262060\remote\profile_0"
            spellCheck={false}
          />
          <button onClick={() => browse(setSaveDir, saveDir)}>찾기</button>
          <button
            onClick={() =>
              run("자동 탐색", async () => {
                const c = await api.detectSaveDirs();
                setCandidates(c);
                if (c.length === 0) return "세이브 폴더를 찾지 못했습니다.";
              })
            }
          >
            자동 탐색
          </button>
        </div>
        {candidates && candidates.length > 0 && (
          <ul className="candidates">
            {candidates.map((c) => (
              <li key={c}>
                <button
                  className="link"
                  onClick={() => {
                    setSaveDir(c);
                    setCandidates(null);
                  }}
                >
                  {c}
                </button>
              </li>
            ))}
          </ul>
        )}
        {check && <div className={`hint ${check.ok ? "ok" : "err"}`}>{check.message}</div>}
      </section>

      <section>
        <label>로그 폴더</label>
        <div className="row">
          <input
            value={logDir}
            onChange={(e) => setLogDir(e.target.value)}
            placeholder={settings.defaultLogDir}
            spellCheck={false}
          />
          <button onClick={() => browse(setLogDir, logDir || settings.effectiveLogDir)}>찾기</button>
        </div>
        <div className="hint">비워두면 기본 위치를 사용합니다.</div>
      </section>

      <section>
        <label>게임 설치 폴더</label>
        <div className="row">
          <input
            value={gameDir}
            onChange={(e) => setGameDir(e.target.value)}
            placeholder={detectedGameDir ?? "…\\steamapps\\common\\DarkestDungeon"}
            spellCheck={false}
          />
          <button onClick={() => browse(setGameDir, gameDir || detectedGameDir || "")}>찾기</button>
          <button onClick={() => run("게임 데이터 로드", () => api.reloadGamedata())}>다시 로드</button>
        </div>
        <GamedataHint s={gamedata} />
      </section>

      <HudSettings />

      <section>
        <label className="check">
          <input
            type="checkbox"
            checked={autoStart}
            onChange={(e) => setAutoStart(e.target.checked)}
          />
          앱 시작 시 자동으로 감시 시작
        </label>
      </section>

      <section className="row wrap">
        <button
          className="primary"
          disabled={busy || !dirty}
          onClick={() => run("저장", async () => (await save(), "설정을 저장했습니다."))}
        >
          설정 저장
        </button>
        {status.running ? (
          <button
            disabled={busy}
            onClick={() => run("감시 중지", async () => (onStatus(await api.stopWatch()), "감시를 중지했습니다."))}
          >
            감시 중지
          </button>
        ) : (
          <button
            className="primary"
            disabled={busy || !saveDir.trim()}
            onClick={() =>
              run("감시 시작", async () => {
                if (dirty) await save();
                const s = await api.startWatch();
                onStatus(s);
                return `감시 시작 (기준본 ${s.baselineFiles}개)`;
              })
            }
          >
            감시 시작
          </button>
        )}
        <button
          disabled={busy || !check?.ok}
          title="현재 세이브를 전부 디코딩해 로그 폴더에 저장"
          onClick={() =>
            run("스냅샷", async () => {
              if (dirty) await save();
              const r = await api.snapshotNow();
              return `스냅샷 ${r.written.length}개 저장` + (r.errors.length ? `, 실패 ${r.errors.length}개: ${r.errors.join("; ")}` : "");
            })
          }
        >
          스냅샷 저장
        </button>
        <button onClick={() => run("폴더 열기", () => api.openLogDir())}>로그 폴더 열기</button>
      </section>

      {message && <div className={`hint ${message.error ? "err" : "ok"}`}>{message.text}</div>}

      {status.running && (
        <section className="status">
          <div>감시 중: {status.dir}</div>
          <div>로그: {status.logDir}</div>
          {status.baselineErrors.length > 0 && (
            <div className="hint err">기준본 디코딩 실패: {status.baselineErrors.join("; ")}</div>
          )}
        </section>
      )}
    </div>
  );
}
