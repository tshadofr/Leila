import { ArrowRight, X } from "lucide-react";
import { api } from "../lib/api";
import type { Target } from "../lib/issues";
import { NEW_ROWS } from "../lib/new-rows";
import "./NewCard.css";

const ID = "new-in-2.5";
const TOP = ["Native renderer", "Path tracing", "Smart detail (experimental)"];
const ON_PLAY = TOP.slice(0, 2);
const top = TOP.flatMap((row) => NEW_ROWS.find((r) => r.row === row) ?? []);

export function NewCard({ dismissed, onGo, onHide }: { dismissed: string[]; onGo: (target: Target) => void; onHide: (id: string) => void }) {
  if (dismissed.includes(ID)) return null;
  const hide = () => {
    onHide(ID);
    void api.dismiss(ID).catch(() => {});
  };
  return (
    <section className="new-card panel" aria-labelledby="new-card-title">
      <header>
        <h2 id="new-card-title">New in 2.5</h2>
        <button className="text-button" onClick={() => onGo({ to: "settings", tab: "new" })}>Show everything</button>
        <button className="new-card-hide" aria-label="Close" title="Don't show this again" onClick={hide}><X size={15} /></button>
      </header>
      <div>
        {top.map(({ row, tab, text }) => (
          <button key={row} onClick={() => onGo(ON_PLAY.includes(row) ? { to: "play", row } : { to: "settings", tab, row })}>
            <strong>{row}</strong>
            <span>{text}</span>
            <ArrowRight size={14} aria-hidden />
          </button>
        ))}
      </div>
    </section>
  );
}
