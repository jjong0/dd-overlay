import { Fragment, useState } from "react";
import type { Advice, GameState, Item } from "../model";
import { Bar, HeroCard } from "./RosterView";
import { CombatPanel } from "./CombatPanel";
import { AdviceCard } from "./AdviceCard";
import { CurioList } from "./CurioList";

function Items({ items, empty }: { items: Item[]; empty: string }) {
  if (items.length === 0) return <div className="dim">{empty}</div>;
  return (
    <div className="items">
      {items.map((it) => (
        <span key={it.kind + it.id} className="item">
          {it.name} <b>{it.amount.toLocaleString()}</b>
        </span>
      ))}
    </div>
  );
}

export function RaidView({ state, advice }: { state: GameState; advice: Advice | null }) {
  const [openId, setOpenId] = useState<string | null>(null);
  const r = state.raid;
  if (!r) return <div className="panel empty">원정 중이 아닙니다. 원정에 출발하면 이 탭이 자동으로 열립니다.</div>;

  const party = r.party
    .map((id) => state.heroes.find((h) => h.id === id))
    .filter((h): h is NonNullable<typeof h> => !!h);
  const torchCls = r.torch > 75 ? "radiant" : r.torch > 50 ? "dim" : r.torch > 25 ? "shadowy" : "dark";

  return (
    <div className="panel raid">
      <div className="estate-title">
        <span className="hero-name">{r.dungeon.name}</span>
        <span className="dim">
          {r.quest.name} · {r.quest.length.name} · {r.quest.difficulty.name}
        </span>
      </div>

      <div className="bar-row torch-row" title={`횃불 ${Math.round(r.torch)} / 100`}>
        <span className="bar-label">횃불</span>
        <Bar value={r.torch} max={100} kind={`torch ${torchCls}`} mark={75} />
        <span className="bar-num">
          {Math.round(r.torch)} {r.torchLevel}
        </span>
      </div>

      <div className="kv">
        {r.quest.goals.map((g, i) => (
          <Fragment key={i}>
            <span>목표: {g.label}</span>
            <span className={g.current >= g.target ? "c-pos" : ""}>
              {g.current} / {g.target}
            </span>
          </Fragment>
        ))}
        {r.map && (
          <>
            <span>위치</span>
            <span>{r.map.location}</span>
            <span>탐험</span>
            <span>
              방 {Math.max(r.map.roomsVisited, r.stats.roomsVisited)}/{r.map.roomsTotal}
              {r.map.roomsScouted > 0 && <span className="dim"> (정찰 {r.map.roomsScouted})</span>}
            </span>
          </>
        )}
        <span>전투 / 처치</span>
        <span>
          {r.stats.battles}회 / {r.stats.monstersDefeated}마리
        </span>
        <span>호기심 물체</span>
        <span>{r.stats.curios}회</span>
      </div>

      {state.combat && <AdviceCard advice={advice} pending={!advice} />}
      {state.combat && <CombatPanel combat={state.combat} />}
      {r.battle && !state.combat && (
        <section className="battle">
          <h4>
            전투 중 · {r.battle.round + 1}라운드
            {r.battle.monstersSurprised && <span className="c-pos"> · 기습 성공</span>}
            {r.battle.partySurprised && <span className="c-neg"> · 기습당함</span>}
          </h4>
          {r.battle.enemies.map((e, i) => (
            <div key={i} className={`bar-row enemy ${e.corpse ? "corpse" : ""}`}>
              <span className="rank">{e.rank}</span>
              <span className="enemy-name">
                {e.name}
                {e.size > 1 && <span className="dim"> (크기 {e.size})</span>}
              </span>
              <Bar value={e.hp} max={e.maxHp ?? e.hp} kind="hp" />
              <span className="bar-num">
                {Math.round(e.hp)}
                {e.maxHp ? `/${e.maxHp}` : ""}
              </span>
            </div>
          ))}
        </section>
      )}

      {!r.battle && <CurioList curios={r.curios} />}

      <section>
        <h4>파티 (앞열부터)</h4>
        <div className="party">
          {party.map((h, i) => (
            <HeroCard key={h.id} h={h} rank={i + 1} open={openId === h.id} onToggle={() => setOpenId(openId === h.id ? null : h.id)} />
          ))}
        </div>
      </section>

      <section>
        <h4>보급품</h4>
        <Items items={r.supplies} empty="없음" />
        <h4>전리품</h4>
        <Items items={r.loot} empty="아직 없음" />
      </section>
    </div>
  );
}
