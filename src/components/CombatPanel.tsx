import { useState } from "react";
import type { AttackCell, CombatView, ThreatCell } from "../model";

const p = (v: number) => `${Math.round(v * 100)}%`;
const n1 = (v: number) => (Math.round(v * 10) / 10).toString();

function AttackCellView({ c }: { c: AttackCell }) {
  const title = [
    `명중 ${p(c.hit)} · 치명 ${p(c.crit)}`,
    `피해 ${c.dmgLow}–${c.dmgHigh} (치명 ${c.critDmg})`,
    `기대 피해 ${n1(c.expected)} · 처치 ${p(c.kill)}`,
    ...c.effects.map((e) => `${e.label} ${p(e.chance)}`),
    ...c.bonuses.map((b) => `+ ${b}`),
  ].join("\n");
  const killCls = c.kill >= 0.75 ? "kill-high" : c.kill >= 0.35 ? "kill-mid" : "";
  return (
    <td className={`cell ${killCls}`} title={title}>
      <div>
        <b>{p(c.hit)}</b> <span className="dim">{c.dmgLow}–{c.dmgHigh}</span>
      </div>
      <div className="sub">
        {c.kill > 0 && <span className="kill">처치 {p(c.kill)}</span>}
        {c.effects
          .filter((e) => e.label !== "표식" || e.chance > 0)
          .map((e) => (
            <span key={e.label} className={e.chance < 0.3 ? "dim" : ""}>
              {" "}
              {e.label} {p(e.chance)}
            </span>
          ))}
        {c.bonuses.length > 0 && <span className="c-pos"> ★</span>}
      </div>
    </td>
  );
}

function ThreatCellView({ c }: { c: ThreatCell }) {
  const title = [
    `명중 ${p(c.hit)} · 치명 ${p(c.crit)}`,
    `피해 ${c.dmgLow}–${c.dmgHigh} (치명 ${c.critDmg})`,
    `기대 스트레스 ${n1(c.stress)}`,
    `체력 0 도달 ${p(c.zeroHp)}`,
    ...(c.death !== null ? [`사망 위험 ${p(c.death)}`] : []),
    ...c.effects.map((e) => `${e.label} ${p(e.chance)}`),
  ].join("\n");
  const danger = (c.death ?? 0) > 0 || c.zeroHp >= 0.2;
  return (
    <td className={`cell ${danger ? "danger-cell" : ""}`} title={title}>
      <div>
        <b>{p(c.hit)}</b> <span className="dim">{c.dmgLow}–{c.dmgHigh}</span>
      </div>
      <div className="sub">
        {c.death !== null && <span className="c-neg">사망 {p(c.death)}</span>}
        {c.death === null && c.zeroHp > 0 && <span className="c-neg">0HP {p(c.zeroHp)}</span>}
        {c.stress >= 1 && <span> 스트 {n1(c.stress)}</span>}
        {c.effects
          .filter((e) => e.chance >= 0.05)
          .map((e) => (
            <span key={e.label}>
              {" "}
              {e.label} {p(e.chance)}
            </span>
          ))}
      </div>
    </td>
  );
}

export function CombatPanel({ combat }: { combat: CombatView }) {
  const [view, setView] = useState<"attack" | "threat">("attack");
  const enemies = combat.enemies;

  return (
    <section className="battle">
      <div className="row">
        <h4 style={{ margin: 0 }}>전투 중 · {combat.round + 1}라운드</h4>
        <span className="dim" title={combat.assumptions.join("\n")}>
          {" "}
          계산 기준 ⓘ
        </span>
        <div className="spacer" />
        <div className="seg">
          <button className={view === "attack" ? "active" : ""} onClick={() => setView("attack")}>
            공격
          </button>
          <button className={view === "threat" ? "active" : ""} onClick={() => setView("threat")}>
            위협
          </button>
        </div>
      </div>

      {view === "attack" ? (
        <table className="combat-table">
          <thead>
            <tr>
              <th />
              {enemies.map((e, i) => (
                <th
                  key={i}
                  className={e.corpse ? "dim" : ""}
                  title={`${e.name}\n종류: ${e.types.join(", ")}\n회피 ${e.dodge} · 방어 ${Math.round(e.prot)}% · 속도 ${e.speed}\n저항: ${e.resist.map(([k, v]) => `${k} ${Math.round(v)}%`).join(", ")}`}
                >
                  <span className="rank">{e.rank}</span> {e.name}
                  <div className="sub">
                    HP {Math.round(e.hp)}
                    {e.maxHp ? `/${e.maxHp}` : ""}
                    {e.stunned && <span className="c-pos"> 기절</span>}
                  </div>
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {combat.heroes.map((h) => [
              <tr key={h.id} className="hero-row">
                <td colSpan={enemies.length + 1}>
                  <span className="rank">{h.rank}</span> <b>{h.name}</b>{" "}
                  <span className="dim">
                    속도 {h.speed} · 선공{" "}
                    {h.actsBefore
                      .map((v, i) => (enemies[i].corpse ? null : `${enemies[i].rank}열 ${p(v)}`))
                      .filter(Boolean)
                      .join(" / ")}
                  </span>
                </td>
              </tr>,
              ...h.skills
                .filter((s) => s.cells.some((c) => c))
                .map((s) => (
                  <tr key={h.id + s.skillId} className={s.usable ? "" : "unusable"}>
                    <td className="skill-name" title={s.usable ? "" : "현재 위치에서 사용할 수 없습니다"}>
                      {s.name}
                      <span className="dim">
                        {" "}
                        {s.level + 1}
                        {s.aoe && " · 광역"}
                      </span>
                    </td>
                    {s.cells.map((c, i) => (c ? <AttackCellView key={i} c={c} /> : <td key={i} className="cell none" />))}
                  </tr>
                )),
            ])}
          </tbody>
        </table>
      ) : (
        <table className="combat-table">
          <thead>
            <tr>
              <th />
              {combat.heroes.map((h) => (
                <th key={h.id}>
                  <span className="rank">{h.rank}</span> {h.name}
                  <div className="sub">HP {Math.round(h.hp * 10) / 10}</div>
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {enemies
              .filter((e) => !e.corpse)
              .map((e) => [
                <tr key={e.rank} className="hero-row">
                  <td colSpan={combat.heroes.length + 1}>
                    <span className="rank">{e.rank}</span> <b>{e.name}</b>
                    {e.stunned && <span className="c-pos"> (기절)</span>}
                  </td>
                </tr>,
                ...e.threats.map((t) => (
                  <tr key={e.rank + t.skillId} className={t.usable ? "" : "unusable"}>
                    <td className="skill-name">
                      {t.name}
                      {t.aoe && <span className="dim"> · 광역</span>}
                    </td>
                    {t.cells.map((c, i) => (c ? <ThreatCellView key={i} c={c} /> : <td key={i} className="cell none" />))}
                  </tr>
                )),
              ])}
          </tbody>
        </table>
      )}
      <div className="hint">흐린 줄 = 현재 위치에서 사용 불가 · ★ = 대상 특효 적용 · 칸에 마우스를 올리면 상세</div>
    </section>
  );
}
