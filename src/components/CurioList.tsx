import type { CurioAdvice } from "../model";

const VERDICT: Record<CurioAdvice["verdict"], [string, string]> = {
  use: ["아이템 사용", "v-use"],
  avoid: ["건드리지 말 것", "v-avoid"],
  caution: ["주의", "v-caution"],
  ok: ["조사 OK", "v-ok"],
  ignore: ["무시", "v-ignore"],
};

export function CurioList({ curios }: { curios: CurioAdvice[] }) {
  if (curios.length === 0) return null;
  const here = curios.filter((c) => c.here);
  const ahead = curios.filter((c) => !c.here);
  const row = (c: CurioAdvice, i: number) => {
    const [label, cls] = VERDICT[c.verdict];
    return (
      <li key={i} className={`curio ${cls}`} title={c.details.join("\n")}>
        <span className={`verdict ${cls}`}>{label}</span> <b>{c.name}</b>
        {!c.here && <span className="dim"> · {c.area}</span>}
        <div className="effects">{c.text}</div>
      </li>
    );
  };
  return (
    <section>
      <h4>호기심 물체</h4>
      {here.length > 0 && (
        <>
          <div className="dim sub-h">현재 구역</div>
          <ul className="curio-list">{here.map(row)}</ul>
        </>
      )}
      {ahead.length > 0 && (
        <>
          <div className="dim sub-h">보이는 다른 구역</div>
          <ul className="curio-list">{ahead.map(row)}</ul>
        </>
      )}
      <div className="hint">항목에 마우스를 올리면 결과 확률이 보입니다 (게임 데이터 기준).</div>
    </section>
  );
}
