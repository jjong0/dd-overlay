import { useState } from "react";
import { api } from "../api";
import type { Advice, Candidate, Preset } from "../model";

const p = (v: number) => `${Math.round(v * 100)}%`;

const PRESETS: [Preset, string][] = [
  ["safe", "안전"],
  ["balanced", "균형"],
  ["fast", "속전"],
];

function MetricLine({ c }: { c: Candidate }) {
  const m = c.metrics;
  return (
    <span className="metrics">
      승 <b>{p(m.win)}</b>
      {m.death >= 0.005 && (
        <span className="c-neg">
          {" "}
          · 사망 {p(m.death)}
        </span>
      )}
      {m.dd >= 0.005 && <span className={m.dd >= 0.3 ? "c-neg" : ""}> · 문턱 {p(m.dd)}</span>}
      <span className="dim">
        {" "}
        · HP −{m.hpLoss.toFixed(1)} · 스트 +{m.stress.toFixed(0)} · {m.rounds.toFixed(1)}R
      </span>
    </span>
  );
}

export function AdviceCard({ advice, pending }: { advice: Advice | null; pending: boolean }) {
  const [showAll, setShowAll] = useState(false);

  const presetBar = (
    <div className="seg">
      {PRESETS.map(([id, label]) => (
        <button key={id} className={advice?.preset === id ? "active" : ""} onClick={() => api.setAdvicePreset(id)}>
          {label}
        </button>
      ))}
    </div>
  );

  if (!advice) {
    return (
      <section className="advice">
        <div className="row">
          <h4 style={{ margin: 0 }}>추천</h4>
          <div className="spacer" />
          {presetBar}
        </div>
        <div className="dim">{pending ? "시뮬레이션 중…" : "전투 중 영웅 차례가 되면 추천이 표시됩니다."}</div>
      </section>
    );
  }

  const best = advice.candidates[0];
  const rest = advice.candidates.slice(1, showAll ? undefined : 3);
  const info = [
    `기준: ${advice.presetLabel}`,
    `후보당 ${advice.simsPerCandidate}회 시뮬레이션 (${advice.elapsedMs}ms)`,
    "이후 영웅 행동은 단순 정책(처치·치유·기절 우선)으로 가정",
    "적은 게임의 monster_brains 가중치대로 행동",
    "가드·반격·은신·소환·아이템·후퇴는 계산하지 않음",
  ].join("\n");

  return (
    <section className="advice">
      <div className="row">
        <h4 style={{ margin: 0 }}>
          추천{advice.actorName && <> · {advice.actorName} 차례</>}
        </h4>
        <span className="dim" title={info}>
          {" "}
          ⓘ
        </span>
        <div className="spacer" />
        {presetBar}
      </div>

      {advice.message && <div className="dim">{advice.message}</div>}

      {best && (
        <div className="best">
          <div className="best-label">▶ {best.label}</div>
          <MetricLine c={best} />
          {best.reasons.length > 0 && <div className="reasons">{best.reasons.join(" · ")}</div>}
        </div>
      )}

      {rest.length > 0 && (
        <ol className="alts" start={2}>
          {rest.map((c, i) => (
            <li key={i} title={c.reasons.join("\n")}>
              <span className="alt-label">{c.label}</span> <MetricLine c={c} />
            </li>
          ))}
        </ol>
      )}
      {advice.candidates.length > 3 && (
        <button className="link more" onClick={() => setShowAll(!showAll)}>
          {showAll ? "접기" : `전체 ${advice.candidates.length}개 보기`}
        </button>
      )}
      {advice.warnings.length > 0 && <div className="hint err">정확도 낮음: {advice.warnings.join("; ")}</div>}
    </section>
  );
}
