import { useEffect, useState } from "react";
import { api, type EnhancementChange, type NativeState, type Options, type Report } from "../lib/api";
import { engineOf, MISSING, TRACING, withNative, withTracing } from "../lib/native";
import { Dialog } from "./Dialog";
import { Card, Choice, Row, Toggle } from "./SettingRow";
import "./RendererBar.css";

type Asked = {
  options: Options; report: Report | null; locked: boolean; flush: () => Promise<void>;
  onChange: (o: Options) => void; onEnhance: (action: EnhancementChange) => void;
};

export function useEngine({ options, report, locked, flush, onChange, onEnhance }: Asked) {
  const [state, setState] = useState<NativeState | null>();
  const [rays, setRays] = useState<string | null>();
  const [asking, setAsking] = useState("");
  useEffect(() => {
    if (!locked || !state) api.nativeState().then(setState, () => setState(null));
  }, [locked]);
  useEffect(() => {
    let live = true;
    flush().then(api.gameOptions).then((list) => { if (live) setRays(list.find(([key]) => key === "ray_reconstruction")?.[1] ?? ""); }, () => { if (live) setRays(""); });
    return () => { live = false; };
  }, [options, flush]);

  const now = engineOf(options, state, report ? report.rtx >= 2 : undefined, rays);
  const ready = state !== undefined && Boolean(report) && rays !== undefined;
  const turnOn = (mode: string) => {
    setAsking("");
    onChange(withTracing(options, mode, now.missing));
    if (now.missing.includes("rr")) {
      onEnhance({ toggle: ["rayReconstruction", true] });
      setRays("on");
    }
  };
  const trace = (mode: string) => {
    if (mode === "0") onChange(withTracing(options, mode, []));
    else if (now.missing.length) setAsking(mode);
    else turnOn(mode);
  };
  return {
    ...now,
    state,
    ready,
    canNative: ready && !locked && !now.nativeWhy,
    canTrace: ready && !locked && !now.tracingWhy,
    stalled: ready && now.tracing !== "0" && now.missing.length > 0,
    setNative: (on: boolean) => onChange(withNative(options, on)),
    trace,
    dialog: asking && (
      <Dialog title="Turn on path tracing?" onClose={() => setAsking("")}>
        <div className="rn-ask">
          <p>Path tracing works only with these, so they are turned on too:</p>
          <ul>{now.missing.map((m) => <li key={m}>{MISSING[m]}</li>)}</ul>
          <p>It costs a lot of speed.</p>
          <div className="rn-ask-buttons">
            <button className="secondary-button" onClick={() => setAsking("")}>Cancel</button>
            <button className="primary-button" onClick={() => turnOn(asking)}>{now.missing.length > 1 ? "Turn all on" : "Turn on"}</button>
          </div>
        </div>
      </Dialog>
    ),
  };
}

export function EngineRows(asked: Asked) {
  const engine = useEngine(asked);
  const stalled = engine.stalled ? { text: "Path tracing works only with DLSS and DLSS Ray Reconstruction on. ", act: () => engine.trace(engine.tracing), label: "Turn on" } : null;
  return (
    <Card title="Renderer" description="Changes take effect the next time the game starts.">
      <Toggle title="Native renderer" hint="Draws the game in a newer, more direct way. When it is off, the game uses Classic. The first start with it takes longer." checked={engine.native} onChange={engine.setNative} disabled={!engine.canNative} blocked={engine.nativeWhy} />
      <Row title="Path tracing" hint="Traces light and shadows for a more natural picture. Needs the Native renderer, DLSS and DLSS Ray Reconstruction. It costs a lot of speed." blocked={engine.tracingWhy} note={stalled}>
        <Choice value={engine.tracing} onChange={engine.trace} options={TRACING} disabled={!engine.canTrace} />
      </Row>
      {engine.dialog}
    </Card>
  );
}
