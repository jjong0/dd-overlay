import { useState } from "react";
import type { Hero, Quirk } from "../model";
import { HeroDetail } from "./HeroDetail";

type SortKey = "roster" | "stress" | "level";

export function Bar({ value, max, kind, mark }: { value: number; max: number; kind: string; mark?: number }) {
  const pct = max > 0 ? Math.max(0, Math.min(100, (value / max) * 100)) : 0;
  return (
    <div className={`bar ${kind}`}>
      <div className="fill" style={{ width: `${pct}%` }} />
      {mark !== undefined && <div className="mark" style={{ left: `${(mark / max) * 100}%` }} />}
    </div>
  );
}

export function QuirkTag({ q }: { q: Quirk }) {
  const cls = q.disease ? "disease" : q.positive ? "pos" : "neg";
  return (
    <span className={`tag ${cls}`} title={q.effects.join("\n") || q.name}>
      {q.locked && "🔒"}
      {q.name}
    </span>
  );
}

export function HeroCard({ h, open, onToggle, rank }: { h: Hero; open: boolean; onToggle: () => void; rank?: number }) {
  const finalHp = h.finalStats?.stats.find((s) => s.key === "max_hp")?.value;
  const maxHp = Math.round((finalHp ?? h.stats?.maxHp ?? 0) * 10) / 10;
  const stressCls = h.stress >= 100 ? "danger" : h.stress >= 50 ? "warn" : "";
  return (
    <div className={`hero ${open ? "open" : ""} ${h.affliction ? "afflicted" : ""}`}>
      <div className="hero-head" onClick={onToggle}>
        {rank !== undefined && <span className="rank">{rank}</span>}
        <span className="hero-name">{h.name}</span>
        <span className="dim">
          {h.class.name} · Lv{h.level}
        </span>
        {h.affliction && <span className="tag disease">{h.affliction.name}</span>}
        {h.virtue && <span className="tag pos">{h.virtue.name}</span>}
        <div className="spacer" />
        {h.building && <span className="badge">{h.building.name}</span>}
        <span className="chev">{open ? "▾" : "▸"}</span>
      </div>
      <div className="hero-bars">
        <div className="bar-row" title={maxHp ? `체력 ${h.hp} / ${maxHp}` : `체력 ${h.hp}`}>
          <span className="bar-label">HP</span>
          <Bar value={h.hp} max={maxHp || h.hp} kind="hp" />
          <span className="bar-num">
            {Math.round(h.hp * 10) / 10}
            {maxHp ? `/${maxHp}` : ""}
          </span>
        </div>
        <div className="bar-row" title={`스트레스 ${h.stress} / 200`}>
          <span className="bar-label">스트레스</span>
          <Bar value={h.stress} max={200} kind={`stress ${stressCls}`} mark={100} />
          <span className={`bar-num ${stressCls}`}>{Math.round(h.stress)}</span>
        </div>
      </div>
      {(h.quirks.length > 0 || h.diseases.length > 0) && (
        <div className="tags">
          {h.diseases.map((q) => (
            <QuirkTag key={q.id} q={q} />
          ))}
          {h.quirks.map((q) => (
            <QuirkTag key={q.id} q={q} />
          ))}
        </div>
      )}
      {open && <HeroDetail h={h} />}
    </div>
  );
}

export function RosterView({ heroes }: { heroes: Hero[] }) {
  const [openId, setOpenId] = useState<string | null>(null);
  const [sort, setSort] = useState<SortKey>("roster");

  const sorted = [...heroes].sort((a, b) => {
    if (sort === "stress") return b.stress - a.stress;
    if (sort === "level") return b.level - a.level || b.resolveXp - a.resolveXp;
    return Number(a.id) - Number(b.id);
  });

  return (
    <div className="panel roster">
      <div className="row">
        <span className="dim">영웅 {heroes.length}명</span>
        <div className="spacer" />
        <select value={sort} onChange={(e) => setSort(e.target.value as SortKey)}>
          <option value="roster">영입순</option>
          <option value="stress">스트레스순</option>
          <option value="level">레벨순</option>
        </select>
      </div>
      {sorted.map((h) => (
        <HeroCard key={h.id} h={h} open={openId === h.id} onToggle={() => setOpenId(openId === h.id ? null : h.id)} />
      ))}
    </div>
  );
}
