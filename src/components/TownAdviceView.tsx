import { useState } from "react";
import type { Todo, TownAdvice } from "../model";

const won = (v: number) => v.toLocaleString();
const PRIORITY: Record<number, [string, string]> = {
  1: ["긴급", "warn"],
  2: ["추천", "changed"],
  3: ["선택", ""],
};

function TodoRow({ t }: { t: Todo }) {
  const [label, cls] = PRIORITY[t.priority] ?? ["", ""];
  return (
    <li className={t.affordable ? "" : "unaffordable"}>
      <span className={`badge ${cls}`}>{label}</span> <b>{t.text}</b>
      {t.cost > 0 && <span className="dim"> · {won(t.cost)}골드</span>}
      {!t.affordable && <span className="c-neg"> (골드 부족)</span>}
      <div className="effects">{t.detail}</div>
    </li>
  );
}

export function TownAdviceView({ advice }: { advice: TownAdvice }) {
  const [showAlts, setShowAlts] = useState(false);
  const e = advice.expedition;
  const stress = advice.todos.filter((t) => t.kind === "stress");
  const sani = advice.todos.filter((t) => t.kind === "sanitarium");
  const ups = advice.todos.filter((t) => t.kind === "upgrade");
  const left = advice.gold - advice.plannedCost;

  return (
    <section className="town-advice">
      <div className="row">
        <h4 style={{ margin: 0 }}>이번 주 할 일</h4>
        <div className="spacer" />
        <span className="dim">
          계획 {won(advice.plannedCost)} / 보유 {won(advice.gold)}골드
          {" · "}
          <span className={left < 0 ? "c-neg" : "c-pos"}>남음 {won(left)}</span>
        </span>
      </div>

      {advice.notes.map((n, i) => (
        <div key={i} className="hint">
          {n}
        </div>
      ))}

      {e && (
        <div className="town-block">
          <h4>1. 원정 준비</h4>
          <div>
            <b>{e.questLabel}</b>
          </div>
          <div className="effects">보상: {e.reward}</div>
          <ol className="party-list">
            {e.party.map((p) => (
              <li key={p.heroId}>
                <span className="rank">{p.rank}</span> <b>{p.name}</b>{" "}
                <span className="dim">
                  {p.className} Lv{p.level}
                </span>
                <div className="effects">이 위치에서 쓸 수 있는 스킬: {p.usable.join(", ") || "없음"}</div>
              </li>
            ))}
          </ol>
          {e.partyNotes.length > 0 && <div className="hint err">{e.partyNotes.join(" · ")}</div>}
          <table className="supply-table">
            <tbody>
              {e.supplies.map((s) => (
                <tr key={s.id || "food"} title={s.reason}>
                  <td>{s.name}</td>
                  <td className="num">×{s.amount}</td>
                  <td className="num dim">{won(s.cost)}</td>
                  <td className="effects">{s.reason}</td>
                </tr>
              ))}
              <tr>
                <td>
                  <b>보급품 합계</b>
                </td>
                <td />
                <td className="num">
                  <b>{won(e.supplyCost)}</b>
                </td>
                <td />
              </tr>
            </tbody>
          </table>
          {e.alternatives.length > 0 && (
            <>
              <button className="link more" onClick={() => setShowAlts(!showAlts)}>
                {showAlts ? "다른 퀘스트 접기" : `다른 퀘스트 ${e.alternatives.length}개`}
              </button>
              {showAlts && (
                <ul className="alts-list">
                  {e.alternatives.map((a, i) => (
                    <li key={i} className="effects">
                      {a}
                    </li>
                  ))}
                </ul>
              )}
            </>
          )}
        </div>
      )}

      <div className="town-block">
        <h4>2. 스트레스 관리</h4>
        {stress.length === 0 ? <div className="dim">추천할 항목이 없습니다.</div> : <ul className="todo-list">{stress.map((t, i) => <TodoRow key={i} t={t} />)}</ul>}
      </div>

      <div className="town-block">
        <h4>3. 요양원</h4>
        {sani.length === 0 ? <div className="dim">추천할 항목이 없습니다.</div> : <ul className="todo-list">{sani.map((t, i) => <TodoRow key={i} t={t} />)}</ul>}
      </div>

      <div className="town-block">
        <h4>4. 장비·스킬 강화</h4>
        {ups.length === 0 ? (
          <div className="dim">지금 살 수 있는 강화가 없습니다 (건물 강화나 레벨이 필요할 수 있음).</div>
        ) : (
          <ul className="todo-list">{ups.map((t, i) => <TodoRow key={i} t={t} />)}</ul>
        )}
      </div>

      <div className="town-block">
        <h4>5. 역마차 영입</h4>
        {advice.recruits.length === 0 ? (
          <div className="dim">영입 후보가 없습니다.</div>
        ) : (
          <ul className="todo-list">
            {advice.recruits.map((r, i) => (
              <li key={i} className={r.recommend ? "" : "unaffordable"}>
                <span className={`badge ${r.recommend ? "changed" : ""}`}>{r.recommend ? "영입" : "보류"}</span> <b>{r.name}</b>{" "}
                <span className="dim">
                  {r.className} Lv{r.level}
                </span>
                <div className="effects">
                  {r.quirks.join(" ")}
                  {r.reasons.length > 0 && ` · ${r.reasons.join(", ")}`}
                </div>
              </li>
            ))}
          </ul>
        )}
      </div>

      <div className="town-block">
        <h4>6. 장신구 배치</h4>
        {advice.trinketMoves.length === 0 ? (
          <div className="dim">지금 배치가 가장 좋습니다.</div>
        ) : (
          <ul className="todo-list">
            {advice.trinketMoves.map((m, i) => (
              <li key={i}>
                <b>{m.trinket}</b> <span className="dim">{m.rarity}</span> · {m.from ?? "보관함"} → <b>{m.to ?? "보관함"}</b>
                <div className="effects">{m.effects}</div>
              </li>
            ))}
          </ul>
        )}
      </div>
    </section>
  );
}
