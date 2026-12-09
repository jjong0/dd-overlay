import { Fragment } from "react";
import type { FinalStats, Hero, StatLine } from "../model";

const pct = (v: number) => `${Math.round(v * 1000) / 10}%`;
const num = (v: number) => {
  const r = Math.round(v * 10) / 10;
  return Number.isInteger(r) ? String(r) : r.toFixed(1);
};

function partsTitle(s: StatLine) {
  const lines = [`기본 ${num(s.base)}${s.unit}`, ...s.parts.map((p) => `${p.text} — ${p.source}`)];
  return lines.join("\n");
}

function StatCell({ s }: { s: StatLine }) {
  const diff = s.value - s.base;
  return (
    <>
      <span>{s.label}</span>
      <span title={partsTitle(s)} className={s.parts.length ? "has-parts" : ""}>
        {num(s.value)}
        {s.unit}
        {Math.abs(diff) >= 0.05 && (
          <span className={diff > 0 ? "c-pos" : "c-neg"}>
            {" "}
            ({diff > 0 ? "+" : ""}
            {num(diff)})
          </span>
        )}
      </span>
    </>
  );
}

function FinalStatsView({ fs }: { fs: FinalStats }) {
  const get = (k: string) => fs.stats.find((s) => s.key === k);
  const dmgLow = get("damage_low");
  const dmgHigh = get("damage_high");
  const order = ["max_hp", "defense_rating", "protection_rating", "speed_rating", "attack_rating", "crit_chance"];
  return (
    <>
      <section>
        <h4 title="직업 기본값 + 장비 단계 + 장신구 + 기벽·질병 + 현재 효과. 값에 마우스를 올리면 출처가 보입니다.">
          최종 스탯 ⓘ <span className="dim">{fs.context}</span>
        </h4>
        <div className="kv stats2">
          {order.map((k) => {
            const s = get(k);
            return s ? <StatCell key={k} s={s} /> : null;
          })}
          {dmgLow && dmgHigh && (
            <>
              <span>피해</span>
              <span
                title={partsTitle(dmgLow)}
                className={dmgLow.parts.length ? "has-parts" : ""}
              >
                {num(dmgLow.value)}–{num(dmgHigh.value)}
                {Math.abs(dmgLow.value - dmgLow.base) >= 0.05 && (
                  <span className="dim">
                    {" "}
                    (기본 {num(dmgLow.base)}–{num(dmgHigh.base)})
                  </span>
                )}
              </span>
            </>
          )}
        </div>
      </section>

      {fs.skills.length > 0 && (
        <section>
          <h4>스킬별 수치</h4>
          <table className="skill-table">
            <thead>
              <tr>
                <th>스킬</th>
                <th>명중</th>
                <th>치명</th>
                <th>피해</th>
                <th>위치 → 대상</th>
              </tr>
            </thead>
            <tbody>
              {fs.skills.map((s) => (
                <tr key={s.id}>
                  <td>
                    {s.name} <span className="dim">{s.level + 1}</span>
                    {s.kind && <span className="dim"> · {s.kind}</span>}
                  </td>
                  <td>{s.accuracy !== null ? num(s.accuracy) : "—"}</td>
                  <td>{s.crit !== null ? `${num(s.crit)}%` : "—"}</td>
                  <td>
                    {s.dmgLow !== null && s.dmgHigh !== null
                      ? `${num(s.dmgLow)}–${num(s.dmgHigh)}`
                      : s.heal
                        ? `치유 ${num(s.heal[0])}–${num(s.heal[1])}`
                        : "—"}
                    {s.dmgMod !== null && s.dmgMod !== 0 && (
                      <span className="dim"> ({s.dmgMod > 0 ? "+" : ""}{Math.round(s.dmgMod * 100)}%)</span>
                    )}
                  </td>
                  <td className="dim">
                    {s.launch} → {s.target}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </section>
      )}

      {(fs.conditional.length > 0 || fs.extras.length > 0) && (
        <section>
          {fs.extras.length > 0 && (
            <>
              <h4>기타 효과 (적용 중)</h4>
              {fs.extras.map((p, i) => (
                <div key={i} className="quirk-line">
                  <span>{p.text}</span>
                  <span className="effects">{p.source}</span>
                </div>
              ))}
            </>
          )}
          {fs.conditional.length > 0 && (
            <>
              <h4 title="대상이나 상황에 따라 적용되는 효과 (최종 스탯에는 포함하지 않음)">조건부 보너스 ⓘ</h4>
              {fs.conditional.map((p, i) => (
                <div key={i} className="quirk-line">
                  <span>{p.text}</span>
                  <span className="effects">{p.source}</span>
                </div>
              ))}
            </>
          )}
        </section>
      )}

      {fs.resistances.length > 0 && (
        <section>
          <h4>저항</h4>
          <div className="kv resist">
            {fs.resistances.map((r) => (
              <Fragment key={r.key}>
                <StatCell s={r} />
              </Fragment>
            ))}
          </div>
        </section>
      )}
    </>
  );
}

export function HeroDetail({ h }: { h: Hero }) {
  const s = h.stats;
  return (
    <div className="hero-detail">
      <div>
        <h4>경험치</h4>
        <div>
          {h.resolveXp}
          {h.nextLevelXp !== null ? ` / ${h.nextLevelXp} (다음 레벨)` : " (최대 레벨)"}
          <span className="dim">
            {" "}
            · 처치 {h.kills}
            {h.deathsDoorVisited ? " · 죽음의 문턱 경험" : ""}
          </span>
        </div>
      </div>

      {h.finalStats ? (
        <FinalStatsView fs={h.finalStats} />
      ) : (
        s && (
          <section>
            <h4>기본 스탯 (게임 데이터 미로드)</h4>
            <div className="kv">
              <span>피해</span>
              <span>
                {s.dmgLow}–{s.dmgHigh}
              </span>
              <span>치명</span>
              <span>{pct(s.crit)}</span>
              <span>속도</span>
              <span>{s.speed}</span>
              <span>회피</span>
              <span>{Math.round(s.dodge * 100)}</span>
              <span>방어</span>
              <span>{pct(s.prot)}</span>
              <span>최대 HP</span>
              <span>{s.maxHp}</span>
            </div>
          </section>
        )
      )}

      {s && (
        <section>
          <h4>장비</h4>
          <div>
            무기 {h.weaponRank + 1}단계 <span className="dim">{s.weapon.name}</span>
          </div>
          <div>
            방어구 {h.armourRank + 1}단계 <span className="dim">{s.armour.name}</span>
          </div>
        </section>
      )}

      <section>
        <h4>장신구</h4>
        {h.trinkets.length === 0 ? (
          <div className="dim">없음</div>
        ) : (
          h.trinkets.map((t) => (
            <div key={t.id} className="trinket">
              <div>
                {t.name} <span className="dim">· {t.rarity.name}</span>
              </div>
              <div className="effects">{t.effects.join(" · ")}</div>
            </div>
          ))
        )}
      </section>

      <section>
        <h4>야영 스킬</h4>
        <div className="skills">
          {h.campingSkills.map((sk) => (
            <span key={sk.id} className="skill">
              {sk.name}
            </span>
          ))}
        </div>
      </section>

      {(h.quirks.length > 0 || h.diseases.length > 0) && (
        <section>
          <h4>기벽 효과</h4>
          {[...h.diseases, ...h.quirks].map((q) => (
            <div key={q.id} className="quirk-line">
              <span className={q.disease ? "c-disease" : q.positive ? "c-pos" : "c-neg"}>
                {q.locked && "🔒"}
                {q.name}
              </span>
              <span className="effects">{q.effects.join(" · ") || "—"}</span>
            </div>
          ))}
        </section>
      )}
    </div>
  );
}
