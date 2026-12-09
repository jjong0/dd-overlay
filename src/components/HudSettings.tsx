import { useEffect, useState } from "react";
import { api } from "../api";
import type { HudConfig } from "../types";

const DEFAULT: HudConfig = { enabled: true, offsetX: 0, offsetY: 0, spread: 1, calibrate: false };

function Slider({
  label,
  value,
  min,
  max,
  step,
  onChange,
  fmt,
}: {
  label: string;
  value: number;
  min: number;
  max: number;
  step: number;
  onChange: (v: number) => void;
  fmt: (v: number) => string;
}) {
  return (
    <label className="slider">
      <span>{label}</span>
      <input type="range" min={min} max={max} step={step} value={value} onChange={(e) => onChange(Number(e.target.value))} />
      <span className="num">{fmt(value)}</span>
    </label>
  );
}

export function HudSettings() {
  const [cfg, setCfg] = useState<HudConfig | null>(null);
  useEffect(() => {
    api.getHudConfig().then(setCfg).catch(() => setCfg(DEFAULT));
  }, []);
  if (!cfg) return null;

  const update = (patch: Partial<HudConfig>) => {
    const next = { ...cfg, ...patch };
    setCfg(next);
    api.setHudConfig(next).catch(() => {});
  };
  const pct = (v: number) => `${v >= 0 ? "+" : ""}${(v * 100).toFixed(1)}%`;

  return (
    <section>
      <label>게임 화면 HUD (F9로 켜기/끄기)</label>
      <label className="check">
        <input type="checkbox" checked={cfg.enabled} onChange={(e) => update({ enabled: e.target.checked })} />
        게임 창 위에 HUD 표시 (테두리 없는 창/창 모드에서만 동작)
      </label>
      <label className="check">
        <input type="checkbox" checked={cfg.calibrate} onChange={(e) => update({ calibrate: e.target.checked })} />
        위치 보정 표시 (전투 화면에서 각 열 표시가 캐릭터 머리 위에 오도록 아래 값을 조절)
      </label>
      <Slider label="좌우 이동" value={cfg.offsetX} min={-0.1} max={0.1} step={0.002} onChange={(v) => update({ offsetX: v })} fmt={pct} />
      <Slider label="상하 이동" value={cfg.offsetY} min={-0.15} max={0.25} step={0.005} onChange={(v) => update({ offsetY: v })} fmt={pct} />
      <Slider label="간격" value={cfg.spread} min={0.8} max={1.2} step={0.005} onChange={(v) => update({ spread: v })} fmt={(v) => `×${v.toFixed(3)}`} />
      <div className="row">
        <button onClick={() => update({ offsetX: 0, offsetY: 0, spread: 1 })}>위치 초기화</button>
      </div>
    </section>
  );
}
