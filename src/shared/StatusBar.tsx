import { useNoticeStore } from "./notices";

export function StatusBar() {
  const notice = useNoticeStore((state) => state.notice);

  return (
    <footer className="status-bar">
      <span aria-hidden="true" className={`status-dot ${notice.kind}`} />
      <span
        aria-atomic="true"
        aria-live={notice.kind === "error" ? "assertive" : "polite"}
        role={notice.kind === "error" ? "alert" : "status"}
      >
        {notice.message}
      </span>
      <span className="status-spacer" />
      <span className="status-fact">No API key needed</span>
    </footer>
  );
}
