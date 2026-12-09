import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { api, onAdviceUpdated, onStateUpdated } from "./api";
import type { Advice, AttackCell, CombatView, GameState } from "./model";
import type { HudConfig } from "./types";

// Approximate x position (fraction of the game width) of each rank in the
// battle view: heroes left of centre (rank 1 nearest), enemies right of it.
const HERO_X = [0.443, 0.344, 0.245, 0.146];
const ENEMY_X = [0.557, 0.656, 0.755, 0.854];
const LABEL_Y = 0.2;

const p = (v: number) => `${Math.round(v * 100)}%`;

function place(base: number, cfg: HudConfig) {
  return 0.5 + (base - 0.5) * cfg.spread + cfg.offsetX;
}

function enemyX(rank: number, size: number, cfg: HudConfig) {
  const i = Math.min(Math.max(rank - 1, 0), 3);
  const j = Math.min(i + Math.max(size, 1) - 1, 3);
  return place((ENEMY_X[i] + ENEMY_X[j]) / 2, cfg);
}

/** Best cell of the acting hero against enemy `ei`: kill chance first, then damage. */
function bestAttack(combat: CombatView, heroId: string | null, ei: number) {
  const h = combat.heroes.find((x) => x.id === heroId);
  if (!h) return null;
  let best: { name: string; cell: AttackCell } | null = null;
  for (const s of h.skills) {
    const c = s.cells[ei];
    if (!s.usable || !c) continue;
    if (!best || c.kill > best.cell.kill + 0.01 || (Math.abs(c.kill - best.cell.kill) <= 0.01 && c.expected > best.cell.expected)) {
      best = { name: s.name, cell: c };
    }
  }
  return best;
}

function Battle({ combat, advice, cfg }: { combat: CombatView; advice: Advice | null; cfg: HudConfig }) {
  const top = LABEL_Y + cfg.offsetY;
  const actor = advice?.actorId ?? null;
  const best = advice?.candidates[0];
  return (
    <>
      <div className="hud-banner">
        {best && advice?.actorName ? (
          <>
            <b>▶ {advice.actorName}: {best.label}</b>
            <span>
              {" "}
              승 {p(best.metrics.win)}
              {best.metrics.death >= 0.005 && <span className="hud-bad"> · 사망 {p(best.metrics.death)}</span>}
              {best.metrics.dd >= 0.05 && <span className="hud-warn"> · 문턱 {p(best.metrics.dd)}</span>}
            </span>
          </>
        ) : (
          <span>{advice?.message ?? "계산 중…"}</span>
        )}
      </div>

      {combat.enemies.map((e, i) => {
        if (e.corpse) return null;
        const a = bestAttack(combat, actor, i);
        return (
          <div key={"e" + i} className="hud-label" style={{ left: `${enemyX(e.rank, e.size, cfg) * 100}%`, top: `${top * 100}%` }}>
            <div className="hud-hp">
              HP {Math.round(e.hp)}
              {e.maxHp ? `/${e.maxHp}` : ""}
              {e.stunned && <span className="hud-good"> 기절</span>}
            </div>
            {a && (
              <div className={a.cell.kill >= 0.5 ? "hud-good" : ""}>
                {a.name} {p(a.cell.hit)}
                {a.cell.kill > 0 && <> · 처치 {p(a.cell.kill)}</>}
              </div>
            )}
          </div>
        );
      })}

      {combat.heroes.map((h, hi) => {
        let zero = 0;
        let death = 0;
        for (const e of combat.enemies) {
          for (const t of e.threats) {
            const c = t.cells[hi];
            if (!t.usable || !c) continue;
            zero = Math.max(zero, c.zeroHp);
            death = Math.max(death, c.death ?? 0);
          }
        }
        if (zero < 0.05 && death === 0) return null;
        return (
          <div key={"h" + h.id} className="hud-label" style={{ left: `${place(HERO_X[h.rank - 1] ?? 0.1, cfg) * 100}%`, top: `${top * 100}%` }}>
            {death > 0 ? <div className="hud-bad">사망 위험 {p(death)}</div> : <div className={zero >= 0.2 ? "hud-bad" : "hud-warn"}>위험 {p(zero)}</div>}
          </div>
        );
      })}
    </>
  );
}

function Calibration({ cfg }: { cfg: HudConfig }) {
  const top = LABEL_Y + cfg.offsetY;
  return (
    <>
      {HERO_X.map((x, i) => (
        <div key={"ch" + i} className="hud-marker hero" style={{ left: `${place(x, cfg) * 100}%`, top: `${top * 100}%` }}>
          영웅 {i + 1}열
        </div>
      ))}
      {ENEMY_X.map((x, i) => (
        <div key={"ce" + i} className="hud-marker enemy" style={{ left: `${place(x, cfg) * 100}%`, top: `${top * 100}%` }}>
          적 {i + 1}열
        </div>
      ))}
    </>
  );
}

export default function Hud() {
  const [state, setState] = useState<GameState | null>(null);
  const [advice, setAdvice] = useState<Advice | null>(null);
  const [cfg, setCfg] = useState<HudConfig | null>(null);

  useEffect(() => {
    document.documentElement.classList.add("hud-root");
    const subs = [
      onStateUpdated((u) => setState(u.state)),
      onAdviceUpdated(setAdvice),
      listen<HudConfig>("hud-config", (e) => setCfg(e.payload)),
    ];
    api.getGameState().then((s) => setState((cur) => cur ?? s)).catch(() => {});
    api.getAdvice().then((a) => setAdvice((cur) => cur ?? a)).catch(() => {});
    api.getHudConfig().then(setCfg).catch(() => {});
    return () => subs.forEach((s) => s.then((u) => u()));
  }, []);

  if (!cfg || !cfg.enabled) return null;
  const raid = state?.raid;
  const town = state?.townAdvice;
  const here = raid?.curios.filter((c) => c.here) ?? [];

  return (
    <div className="hud">
      {cfg.calibrate && <Calibration cfg={cfg} />}

      {state?.combat && raid?.battle && <Battle combat={state.combat} advice={advice} cfg={cfg} />}

      {raid && !raid.battle && here.length > 0 && (
        <div className="hud-banner">
          {here.map((c, i) => (
            <div key={i} className={c.verdict === "avoid" ? "hud-bad" : c.verdict === "use" ? "hud-good" : c.verdict === "caution" ? "hud-warn" : ""}>
              <b>{c.name}</b> — {c.text}
            </div>
          ))}
        </div>
      )}

      {!raid && town && (
        <div className="hud-corner">
          <div>
            <b>이번 주 할 일</b>{" "}
            <span className="dim">
              골드 {town.gold.toLocaleString()} → {(town.gold - town.plannedCost).toLocaleString()}
            </span>
          </div>
          {town.expedition && (
            <div>
              원정: {town.expedition.questLabel}
              <div className="dim">{town.expedition.party.map((m) => `${m.rank}.${m.name}`).join(" ")}</div>
            </div>
          )}
          {town.todos
            .filter((t) => t.priority <= 2 && t.cost > 0)
            .slice(0, 4)
            .map((t, i) => (
              <div key={i} className={t.priority === 1 ? "hud-warn" : ""}>
                · {t.text}
              </div>
            ))}
        </div>
      )}
    </div>
  );
}
