import type { GameState } from "../model";
import { TownAdviceView } from "./TownAdviceView";

const MODE: Record<string, string> = {
  base: "기본",
  radiant: "광휘",
  stygian: "스틱스",
  bloodmoon: "핏빛 달",
};

export function EstateView({ state }: { state: GameState }) {
  const e = state.estate;
  if (!e) return <div className="panel empty">영지 세이브를 읽지 못했습니다.</div>;

  const stressed = state.heroes.filter((h) => h.stress >= 50).length;
  const diseased = state.heroes.filter((h) => h.diseases.length > 0).length;
  const afflicted = state.heroes.filter((h) => h.affliction).length;

  return (
    <div className="panel estate">
      <div className="estate-title">
        <span className="hero-name">{e.name || "영지"}</span>
        <span className="dim">{MODE[e.gameMode] ?? e.gameMode}</span>
        <div className="spacer" />
        {e.inRaid ? (
          <span className="badge warn">원정 중{e.raidDungeon ? `: ${e.raidDungeon.name}` : ""}</span>
        ) : (
          <span className="badge">영지</span>
        )}
      </div>

      <div className="wallet">
        {e.wallet.map((c) => (
          <div key={c.id} className="coin">
            <span className="dim">{c.name}</span>
            <span className="amount">{c.amount.toLocaleString()}</span>
          </div>
        ))}
      </div>

      <div className="kv">
        <span>영웅</span>
        <span>{e.rosterCount}명</span>
        <span>스트레스 50+</span>
        <span className={stressed ? "c-neg" : ""}>{stressed}명</span>
        <span>질병</span>
        <span className={diseased ? "c-disease" : ""}>{diseased}명</span>
        <span>고통 상태</span>
        <span className={afflicted ? "c-neg" : ""}>{afflicted}명</span>
      </div>

      <div className="hint">
        마지막 저장 {e.saveTime} · 갱신 {state.updatedAt}
        {!state.gamedataLoaded && " · 게임 데이터 미로드 (이름이 ID로 표시됨)"}
      </div>
      {state.warnings.length > 0 && <div className="hint err">{state.warnings.join("; ")}</div>}

      {state.townAdvice && <TownAdviceView advice={state.townAdvice} />}
    </div>
  );
}
