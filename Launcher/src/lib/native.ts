import type { NativeState, Options } from "./api";
import { isOn } from "./upscale";

export type Engine = {
  native: boolean;
  tracing: string;
  nativeWhy: string;
  nativeMore: string;
  chosen: boolean;
  unsure: boolean;
  tracingWhy: string;
  missing: Missing[];
};
export type Missing = "native" | "dlss" | "rr";

export const MISSING: Record<Missing, string> = { native: "Native renderer", dlss: "DLSS", rr: "DLSS Ray Reconstruction" };
export const TRACING = [
  { value: "0", label: "Off" },
  { value: "lite", label: "Lite" },
  { value: "full", label: "Full" },
  { value: "vipt", label: "Maximum (experimental)" },
];

const SHORT: Record<string, string> = {
  off: "Needs Resizable BAR, which is off here.",
  "off-windows": "Needs Resizable BAR, which is off here.",
  "no-bar": "Needs Resizable BAR, which this PC does not have.",
  windows: "Needs Windows 11 24H2 or newer.",
  driver: "Needs a newer graphics driver.",
  card: "Needs a newer graphics card.",
};

const CANNOT: Record<string, string> = {
  off: "Native needs Resizable BAR, which is off on this PC. You turn it on in the PC's BIOS.",
  "off-windows": "Native needs Resizable BAR, which is off on this PC, and Windows 11 24H2 or newer.",
  "no-bar": "Native needs Resizable BAR, and this PC does not have it.",
  windows: "Native needs Windows 11 24H2 or newer.",
  driver: "Native needs a newer graphics driver.",
  card: "Native needs a newer graphics card.",
};

export function engineOf(o: Options, state: NativeState | null | undefined, rtx: boolean | undefined, reconstruction?: string | null): Engine {
  const saved = o.renderer ?? {};
  const blocked = state?.can === false;
  const native = saved.NATIVE === "1" && !blocked;
  const safe = Boolean(o.fixes.LEILA_SAFE_PICTURE);
  const tracing = native && !safe && rtx !== false ? saved.PT_MODE ?? "0" : "0";
  const missing: Missing[] = [];
  if (!native) missing.push("native");
  if (o.upscaler !== "auto" && o.upscaler !== "dlss") missing.push("dlss");
  if (!isOn(reconstruction)) missing.push("rr");
  return {
    native,
    tracing,
    missing,
    chosen: Boolean(saved.NATIVE),
    nativeWhy: blocked ? SHORT[state?.why ?? ""] ?? "Does not work on this PC." : "",
    nativeMore: blocked ? CANNOT[state?.why ?? ""] ?? "Native does not work on this PC." : "",
    unsure: state?.can === null && !saved.NATIVE,
    tracingWhy: safe ? "Stays off while the fix for grainy water or strange lighting is on."
      : rtx === false ? (blocked ? "Needs an NVIDIA RTX card and Native." : "Needs an NVIDIA RTX card.")
      : blocked ? "Works only with Native." : "",
  };
}

export function withNative(o: Options, on: boolean): Options {
  const renderer: Record<string, string> = { ...o.renderer, NATIVE: on ? "1" : "0" };
  if (!on) delete renderer.PT_MODE;
  return { ...o, renderer };
}

export function withTracing(o: Options, mode: string, missing: Missing[]): Options {
  const renderer = { ...o.renderer };
  if (mode === "0") delete renderer.PT_MODE;
  else {
    renderer.PT_MODE = mode;
    if (missing.includes("native")) renderer.NATIVE = "1";
  }
  return { ...o, renderer, upscaler: mode !== "0" && missing.includes("dlss") ? "auto" : o.upscaler };
}
