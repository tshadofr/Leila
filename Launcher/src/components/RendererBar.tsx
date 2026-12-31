import { useRef, useState } from "react";
import { createPortal } from "react-dom";
import { Check, ChevronDown, Cpu, Minus, RotateCcw, Search, SlidersHorizontal, X } from "lucide-react";
import catalog from "../renderer.json";
import type { EnhancementChange, Options, Report } from "../lib/api";
import { type Missing, TRACING } from "../lib/native";
import { say } from "../text/say";
import { Dialog } from "./Dialog";
import { useEngine } from "./EngineChoice";
import { Choice } from "./SettingRow";
import "./RendererBar.css";

type Control = { key: string; label: string; help: string; init: string; choices?: string[][]; needs?: string };
type Section = { title: string; scope: string; rows: Control[] };
const all: Section[] = catalog;
const controls = new Map(all.flatMap((s) => s.rows.map((c) => [c.key, c] as const)));
const inBar = all.filter((s) => s.scope === "bar").flatMap((s) => s.rows.map((c) => c.key));


const LAST: Record<string, string> = {
  bar: "The last start used Classic, because Native could not use Resizable BAR.",
  card: "The last start used Classic, because the graphics card or its driver lacks something Native needs.",
  version: "The last start used Classic, because Native does not work with this version of the game.",
  space: "The last start used Classic, because there was not enough free space to get Native ready.",
  other: "The last start used Classic, because Native could not start. The log has the details.",
};

const NEEDS: Record<string, string> = {
  full: "Pick Full path tracing first.",
  trace: "Pick Lite or Full path tracing first.",
  untraced: "Turn path tracing off first.",
  mirror: "Pick Lite or Full path tracing and turn on Full-detail reflections first.",
  bounce: "Pick Full path tracing and turn on Traced indirect light first.",
};
const PARENT: Record<string, { key: string }> = { beer: { key: "RR_RAW_TITLE" }, folds: { key: "RAW_SHADOWS" } };
const TRACING_NEEDS: [Missing, string][] = [["native", "Native"], ["dlss", "DLSS"], ["rr", "Ray Reconstruction"]];
const ALSO_SAFE = /^(ACHIEVEMENT.*|D3D12_DRED)$/;

function Picker({ label, value, choices, disabled, select }: {
  label: string; value: string; choices: string[][]; disabled: boolean; select: (v: string) => void;
}) {
  return (
    <span className="rn-picker">
      <select aria-label={label} value={value} disabled={disabled} onChange={(e) => select(e.target.value)}>
        {choices.map(([v, text]) => <option key={v} value={v}>{text}</option>)}
      </select>
      <ChevronDown size={14} aria-hidden />
    </span>
  );
}

function Engine({ name, row, tag, line, on, picked, best, why, off, first, choose, more }: {
  name: string; row?: string; tag?: string; line: string; on: boolean; picked?: boolean; best?: boolean; why?: string; off: boolean; first: boolean; choose: () => void; more?: () => void;
}) {
  const id = `rn-${name.toLowerCase()}-line`;
  return (
    <div className="rn-tile" data-row={row} tabIndex={-1} data-on={on} data-blocked={Boolean(why)}>
      <button type="button" className="rn-pick" role="radio" aria-checked={on} aria-disabled={off || Boolean(why)} aria-describedby={id} tabIndex={first ? 0 : -1} onClick={() => { if (!off && !why && !on) choose(); }}>
        <span className="rn-mark" aria-hidden>{on && <Check size={12} strokeWidth={3} />}</span>
        <strong>{name}</strong>
      </button>
      {tag && <em>{tag}</em>}
      <p id={id}>{why || line}{why && more && <> <button type="button" className="text-button" onClick={more}>Learn more</button></>}</p>
      {on && <p className="rn-state"><span>In use</span>{" "}{best ? <span>Best for this PC</span> : picked && <span>Picked for your PC</span>}</p>}
    </div>
  );
}

export function RendererBar({ options, onChange, onEnhance, flush, locked, report }: {
  options: Options; onChange: (o: Options) => void; onEnhance: (action: EnhancementChange) => void; flush: () => Promise<void>; locked: boolean; report: Report | null;
}) {
  const panel = useRef<HTMLDialogElement>(null);
  const [section, setSection] = useState(0);
  const [search, setSearch] = useState("");
  const [draft, setDraft] = useState<Record<string, string>>({});
  const [explain, setExplain] = useState(false);
  const engine = useEngine({ options, report, locked, flush, onChange, onEnhance });
  const { native, state, tracing: profile } = engine;

  const saved = options.renderer ?? {};
  const read = (key: string, values: Record<string, string>) => values[key] ?? controls.get(key)!.init;
  const at = (key: string) => read(key, draft);
  const safe = Boolean(options.fixes.LEILA_SAFE_PICTURE);
  const changed = (values: Record<string, string>, key: string, v: string) => {
    const next = { ...values, [key]: v };
    if (v === controls.get(key)!.init) delete next[key];
    return next;
  };

  const sections = all.filter((s) => s.scope === "both" || s.scope === (native ? "native" : "classic"));
  const traced = profile === "full" || profile === "lite";
  const raw = at("RR_RAW_TITLE") === "beer";
  const met: Record<string, boolean> = {
    trace: traced,
    full: profile === "full",
    beer: raw,
    untraced: profile === "0",
    folds: profile === "0" && at("RAW_SHADOWS") === "sun",
    mirror: traced && raw,
    bounce: profile === "full" && at("PT_ENABLE_GI") === "1",
  };
  const why = (c: Control) => {
    if (safe && !ALSO_SAFE.test(c.key)) return "Stays off while the fix for grainy water or strange lighting is on.";
    if (!c.needs || (met[c.needs] ?? at(c.needs) === "1")) return "";
    return NEEDS[c.needs] ?? `Turn on ${say(controls.get(PARENT[c.needs]?.key ?? c.needs)!.label)} first.`;
  };

  const filter = search.trim().toLowerCase();
  const found = (c: Control) => [c.label, c.help, say(c.label), say(c.help)].some((t) => t.toLowerCase().includes(filter));
  const top = () => panel.current?.querySelector(".rn-options")?.scrollTo(0, 0);
  const open = () => {
    setDraft({ ...saved });
    setSearch("");
    setSection(0);
    panel.current?.showModal();
    top();
  };
  const close = () => panel.current?.close();
  const go = (n: number) => {
    setSection(n);
    setSearch("");
    top();
  };
  const outside = (e: React.MouseEvent<HTMLDialogElement>) => {
    if (e.target !== e.currentTarget) return;
    const r = e.currentTarget.getBoundingClientRect();
    if (e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom) close();
  };

  const arrows = (e: React.KeyboardEvent<HTMLDivElement>) => {
    if (!/^Arrow/.test(e.key) || !(e.target as HTMLElement).matches("[role=radio]")) return;
    e.preventDefault();
    const other = e.currentTarget.querySelector<HTMLButtonElement>("[role=radio][aria-checked=false]:not([aria-disabled=true])");
    other?.focus();
    other?.click();
  };

  const last = native && state?.last ? LAST[state.last] ?? LAST.other : "";
  return (
    <>
      <section className="rn-card" aria-labelledby="rn-heading">
        <header>
          <h2 id="rn-heading">Renderer</h2>
          <button type="button" className="rn-open" disabled={locked} onClick={open} aria-haspopup="dialog"><SlidersHorizontal size={14} />Fine-tune</button>
        </header>
        <div className="rn-tiles" data-short={Boolean(engine.tracingWhy)}>
          <div className="rn-engines" role="radiogroup" aria-labelledby="rn-heading" onKeyDown={arrows}>
            <Engine name="Native" row="Native renderer" tag="New in 2.5" line="The new way to draw the game." on={engine.ready && native} picked={!engine.chosen} why={engine.nativeWhy} off={!engine.canNative} first={native} choose={() => engine.setNative(true)} more={() => setExplain(true)} />
            <Engine name="Classic" line="Works on every PC." on={engine.ready && !native} best={Boolean(engine.nativeWhy)} off={!engine.canNative} first={!native} choose={() => engine.setNative(false)} />
          </div>
          <div className="rn-tile rn-trace" role="group" aria-label="Path tracing" data-row="Path tracing" tabIndex={-1} data-on={profile !== "0"} data-blocked={Boolean(engine.tracingWhy)}>
            <strong>Path tracing</strong>
            <p id="rn-trace-line">{engine.tracingWhy || "Traces light and shadows. It costs a lot of speed."}</p>
            {!engine.tracingWhy && <>
              <button type="button" className="rn-switch" role="switch" aria-label="Path tracing" aria-describedby="rn-trace-line" aria-checked={profile !== "0"} disabled={!engine.canTrace} onClick={() => engine.trace(profile === "0" ? "full" : "0")}><span /></button>
              <div className="rn-strength" role="group" aria-label="Path tracing strength"><Choice value={profile} options={TRACING.slice(1)} onChange={engine.trace} disabled={!engine.canTrace} /></div>
              <ul className="rn-needs">
                {TRACING_NEEDS.map(([key, name]) => {
                  const met = engine.ready && !engine.missing.includes(key);
                  return <li key={key} data-met={met}>{met ? <Check size={13} aria-hidden /> : <Minus size={13} aria-hidden />}{name}{" "}<span className="sr-only">{met ? "On" : "Off"}</span></li>;
                })}
                {engine.stalled && <li><button type="button" className="text-button" disabled={!engine.canTrace} onClick={() => engine.trace(profile)}>Turn on</button></li>}
              </ul>
            </>}
          </div>
        </div>
        {last ? <p className="rn-note" role="status">{last}</p> : engine.unsure && <p className="rn-note">Leila could not tell if Native works on this PC, so the game uses Classic. You can turn Native on and try it.</p>}
      </section>
      {explain && engine.nativeMore && (
        <Dialog title="Why Native is not used here" onClose={() => setExplain(false)}>
          <div className="rn-ask">
            <p>Classic is the best choice for this PC, and you don't have to change anything.</p>
            <p>{engine.nativeMore}</p>
            <div className="rn-ask-buttons"><button className="primary-button" onClick={() => setExplain(false)}>Close</button></div>
          </div>
        </Dialog>
      )}
      {engine.dialog}
      {createPortal(
        <dialog className="rn-panel" ref={panel} aria-labelledby="rn-title" onClick={outside}>
          <header>
            <span className="rn-icon"><Cpu size={21} /></span>
            <div>
              <h2 id="rn-title">Engine settings</h2>
              <p>{native ? "Native" : "Classic"}</p>
            </div>
            <button className="rn-close" aria-label="Close" onClick={close}><X size={20} /></button>
          </header>
          <div className="rn-body">
            <div className="rn-nav">
              <label>
                <Search size={16} />
                <input aria-label="Search settings" placeholder="Search settings" type="search" value={search} onChange={(e) => { setSearch(e.target.value); top(); }} />
              </label>
              {sections.map((s, i) => (
                <button key={s.title} onClick={() => go(i)} aria-pressed={!filter && i === section}>
                  {s.title}{!filter && i === section && <span />}
                </button>
              ))}
            </div>
            <div className="rn-options">
              {filter && !sections.some((s) => s.rows.some(found)) && <p>No setting found.</p>}
              {sections.map((s, i) => {
                const rows = filter ? s.rows.filter(found) : section === i ? s.rows : [];
                if (!rows.length) return null;
                return (
                  <section key={s.title}>
                    <h3>{s.title}</h3>
                    {rows.map((c) => {
                      const v = at(c.key);
                      const reason = why(c);
                      const off = locked || Boolean(reason);
                      const choose = (n: string) => setDraft((d) => changed(d, c.key, n));
                      return (
                        <div key={c.key} className="rn-row" data-blocked={Boolean(reason)}>
                          <div>
                            <strong>{c.label}</strong>
                            <p id={`rn-${c.key}`}>{reason || c.help}</p>
                          </div>
                          {c.choices
                            ? <Picker label={c.label} choices={c.choices} value={v} disabled={off} select={choose} />
                            : <button className="rn-switch" role="switch" aria-label={c.label} aria-describedby={`rn-${c.key}`} aria-checked={v === "1"} disabled={off} onClick={() => choose(v === "1" ? "0" : "1")}><span /></button>}
                        </div>
                      );
                    })}
                  </section>
                );
              })}
            </div>
          </div>
          <footer>
            <button className="rn-reset" disabled={locked} onClick={() => setDraft((d) => Object.fromEntries(Object.entries(d).filter(([key]) => inBar.includes(key))))}><RotateCcw size={14} />Reset all</button>
            <button className="rn-cancel" onClick={close}>Cancel</button>
            <button className="rn-apply" disabled={locked} onClick={() => { onChange({ ...options, renderer: draft }); close(); }}><Check size={16} />Apply</button>
          </footer>
        </dialog>,
        document.body,
      )}
    </>
  );
}
