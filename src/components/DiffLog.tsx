import { useState } from "react";
import { api } from "../api";
import type { ChangePreview, SaveChangeEvent } from "../types";

interface Props {
  events: SaveChangeEvent[];
  watching: boolean;
  onClear: () => void;
}

const COLLAPSED_ROWS = 6;

/** `…heroes.1.hero_file_data.raw_data.base_root.m_Stress` -> `…heroes.1.~.m_Stress`, drop `base_root.` */
function shortPath(p: string) {
  return p.replace(/\.hero_file_data\.raw_data\.base_root/g, ".~").replace(/^base_root\./, "");
}

function Row({ c }: { c: ChangePreview }) {
  const sign = c.kind === "added" ? "+" : c.kind === "removed" ? "−" : "~";
  return (
    <li className={`change ${c.kind}`} title={c.path}>
      <span className="sign">{sign}</span>
      <span className="path">{shortPath(c.path)}</span>
      {c.kind === "changed" && (
        <span className="vals">
          {c.old} <span className="arrow">→</span> {c.new}
        </span>
      )}
      {c.kind === "added" && <span className="vals">{c.new}</span>}
      {c.kind === "removed" && <span className="vals dim">{c.old}</span>}
    </li>
  );
}

function EventCard({ ev }: { ev: SaveChangeEvent }) {
  const [open, setOpen] = useState(false);
  const rows = open ? ev.entries : ev.entries.slice(0, COLLAPSED_ROWS);
  const hidden = ev.total - rows.length;

  return (
    <div className={`event ${ev.error ? "has-error" : ""}`}>
      <div className="event-head">
        <span className="time">{ev.time}</span>
        <span className="file">{ev.file.replace(/^persist\./, "").replace(/\.json$/, "")}</span>
        {ev.initial ? (
          <span className="badge">새 파일</span>
        ) : (
          <span className="counts">
            {ev.counts.changed > 0 && <span className="badge changed">~{ev.counts.changed}</span>}
            {ev.counts.added > 0 && <span className="badge added">+{ev.counts.added}</span>}
            {ev.counts.removed > 0 && <span className="badge removed">−{ev.counts.removed}</span>}
            {ev.total === 0 && <span className="badge">값 변화 없음</span>}
          </span>
        )}
        <div className="spacer" />
        {ev.logPath && (
          <button className="link" onClick={() => api.openLogFile(ev.logPath!)}>
            json
          </button>
        )}
        {ev.diffPath && (
          <button className="link" onClick={() => api.openLogFile(ev.diffPath!)}>
            diff
          </button>
        )}
      </div>
      {ev.error && <div className="hint err">{ev.error}</div>}
      {ev.summary.length > 0 && (
        <ul className="summary">
          {ev.summary.map((s, i) => (
            <li key={i}>{s}</li>
          ))}
        </ul>
      )}
      {rows.length > 0 && (
        <ul className="changes">
          {rows.map((c, i) => (
            <Row key={i} c={c} />
          ))}
        </ul>
      )}
      {(hidden > 0 || open) && ev.entries.length > COLLAPSED_ROWS && (
        <button className="link more" onClick={() => setOpen(!open)}>
          {open
            ? "접기"
            : `+${hidden}건 더 보기`}
          {open && ev.total > ev.entries.length && ` (UI에는 ${ev.entries.length}건까지만, 전체는 diff 파일 참고)`}
        </button>
      )}
    </div>
  );
}

export function DiffLog({ events, watching, onClear }: Props) {
  if (events.length === 0) {
    return (
      <div className="panel empty">
        {watching
          ? "감시 중입니다. 게임에서 세이브가 일어나면 여기에 변경 내역이 표시됩니다."
          : "감시가 꺼져 있습니다. 설정 탭에서 세이브 폴더를 지정하고 감시를 시작하세요."}
      </div>
    );
  }
  return (
    <div className="panel log">
      <div className="row">
        <span className="dim">{events.length}개 이벤트</span>
        <div className="spacer" />
        <button className="link" onClick={onClear}>
          지우기
        </button>
      </div>
      {events.map((ev) => (
        <EventCard key={ev.id} ev={ev} />
      ))}
    </div>
  );
}
