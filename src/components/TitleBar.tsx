import { getCurrentWindow } from "@tauri-apps/api/window";

interface Props {
  clickThrough: boolean;
  watching: boolean;
  onToggleClickThrough: () => void;
}

export function TitleBar({ clickThrough, watching, onToggleClickThrough }: Props) {
  return (
    <header className="titlebar" data-tauri-drag-region>
      <span className="title" data-tauri-drag-region>
        DD Overlay
      </span>
      <span
        className={`dot ${watching ? "on" : ""}`}
        title={watching ? "감시 중" : "감시 중지됨"}
        data-tauri-drag-region
      />
      {clickThrough && <span className="badge warn">클릭 통과 · F8로 해제</span>}
      <div className="spacer" data-tauri-drag-region />
      <button
        className="icon-btn"
        title="클릭 통과 켜기 (F8)"
        onClick={onToggleClickThrough}
      >
        F8
      </button>
      <button className="icon-btn" title="닫기" onClick={() => getCurrentWindow().close()}>
        ✕
      </button>
    </header>
  );
}
