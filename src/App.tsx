import { useEffect, useState } from "react";
import { api, errMsg, onAdviceUpdated, onClickThroughChanged, onGamedataStatus, onSaveChanged, onStateUpdated } from "./api";
import { TitleBar } from "./components/TitleBar";
import { SettingsPanel } from "./components/SettingsPanel";
import { DiffLog } from "./components/DiffLog";
import { RosterView } from "./components/RosterView";
import { EstateView } from "./components/EstateView";
import { RaidView } from "./components/RaidView";
import type { SaveChangeEvent, SettingsView, WatchStatus } from "./types";
import type { Advice, GameDataStatus, GameState } from "./model";

const MAX_EVENTS = 200;

type Tab = "estate" | "raid" | "heroes" | "log" | "settings";

export default function App() {
  const [tab, setTab] = useState<Tab>("heroes");
  const [settings, setSettings] = useState<SettingsView | null>(null);
  const [status, setStatus] = useState<WatchStatus | null>(null);
  const [events, setEvents] = useState<SaveChangeEvent[]>([]);
  const [game, setGame] = useState<GameState | null>(null);
  const [gamedata, setGamedata] = useState<GameDataStatus>({ state: "", info: null, error: null });
  const [clickThrough, setClickThrough] = useState(false);
  const [advice, setAdvice] = useState<Advice | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);

  useEffect(() => {
    // Subscribe first so no event is missed between the initial fetch and listen.
    const subs = [
      onSaveChanged((ev) => setEvents((prev) => [ev, ...prev].slice(0, MAX_EVENTS))),
      onClickThroughChanged(setClickThrough),
      onStateUpdated((u) =>
        setGame((prev) => {
          // Jump to the expedition tab when a raid starts; back to heroes when it ends.
          if (!prev?.raid && u.state.raid) setTab((t) => (t === "settings" ? t : "raid"));
          if (prev?.raid && !u.state.raid) setTab((t) => (t === "raid" ? "estate" : t));
          return u.state;
        }),
      ),
      onGamedataStatus(setGamedata),
      onAdviceUpdated(setAdvice),
    ];
    api.getAdvice().then((a) => setAdvice((cur) => cur ?? a)).catch(() => {});

    Promise.all([
      api.getSettings(),
      api.getWatchStatus(),
      api.getClickThrough(),
      api.getGameState(),
      api.getGamedataStatus(),
    ])
      .then(([s, st, ct, gs, gd]) => {
        setSettings(s);
        setStatus(st);
        setClickThrough(ct);
        setGame((cur) => cur ?? gs);
        if (gs?.raid) setTab("raid");
        setGamedata((cur) => (cur.state ? cur : gd));
        if (!s.saveDir) setTab("settings");
      })
      .catch((e) => setLoadError(errMsg(e)));

    return () => {
      subs.forEach((p) => p.then((unlisten) => unlisten()));
    };
  }, []);

  if (loadError) return <div className="app"><div className="panel hint err">{loadError}</div></div>;
  if (!settings || !status) return <div className="app" />;

  const noState = (
    <div className="panel empty">
      {status.running ? "세이브를 읽는 중입니다…" : "설정 탭에서 세이브 폴더를 지정하고 감시를 시작하세요."}
    </div>
  );

  return (
    <div className={`app ${clickThrough ? "click-through" : ""}`}>
      <TitleBar
        clickThrough={clickThrough}
        watching={status.running}
        onToggleClickThrough={() => api.setClickThrough(true)}
      />
      <nav className="tabs">
        <button className={tab === "estate" ? "active" : ""} onClick={() => setTab("estate")}>
          영지
        </button>
        {game?.raid && (
          <button className={`${tab === "raid" ? "active" : ""} raid-tab`} onClick={() => setTab("raid")}>
            원정
          </button>
        )}
        <button className={tab === "heroes" ? "active" : ""} onClick={() => setTab("heroes")}>
          영웅{game ? ` (${game.heroes.length})` : ""}
        </button>
        <button className={tab === "log" ? "active" : ""} onClick={() => setTab("log")}>
          변경 로그{events.length > 0 && ` (${events.length})`}
        </button>
        <button className={tab === "settings" ? "active" : ""} onClick={() => setTab("settings")}>
          설정
        </button>
      </nav>
      {gamedata.state === "loading" && <div className="loading-strip">게임 데이터 로드 중…</div>}
      <main>
        {tab === "estate" && (game ? <EstateView state={game} /> : noState)}
        {tab === "raid" && (game ? <RaidView state={game} advice={advice} /> : noState)}
        {tab === "heroes" && (game ? <RosterView heroes={game.heroes} /> : noState)}
        {tab === "log" && <DiffLog events={events} watching={status.running} onClear={() => setEvents([])} />}
        {tab === "settings" && (
          <SettingsPanel
            settings={settings}
            status={status}
            gamedata={gamedata}
            onSettings={setSettings}
            onStatus={setStatus}
          />
        )}
      </main>
    </div>
  );
}
