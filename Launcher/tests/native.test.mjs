import assert from "node:assert/strict";
import { tmpdir } from "node:os";
import path from "node:path";
import { after, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { createServer } from "vite";

let server, lib;
before(async () => {
  server = await createServer({ root: fileURLToPath(new URL("..", import.meta.url)), logLevel: "error", server: { middlewareMode: true, watch: null }, appType: "custom", optimizeDeps: { noDiscovery: true, include: [] }, cacheDir: path.join(tmpdir(), "leila-native-test") });
  lib = await server.ssrLoadModule("/src/lib/native.ts");
});
after(() => server?.close());

const start = { upscaler: "auto", fixes: {}, renderer: {} };
const yes = { can: true, why: null, smallData: false, last: null };
const no = { ...yes, can: false, why: "off" };
const unknown = { ...yes, can: null };

test("a new player starts with Classic, and Native is one click away", () => {
  const seen = (state, rtx = true) => { const e = lib.engineOf(start, state, rtx, "on"); return [e.native, e.tracing]; };
  assert.equal(lib.engineOf({ ...start, renderer: { NATIVE: "1" } }, yes, true, "on").native, true);
  for (const state of [yes, no, unknown, null, undefined]) assert.deepEqual(seen(state), [false, "0"]);
  const unsure = (o, state) => lib.engineOf(o, state, true, "on").unsure;
  assert.deepEqual([unknown, yes, no, null, undefined].map((state) => unsure(start, state)), [true, false, false, false, false]);
  assert.equal(unsure({ ...start, renderer: { NATIVE: "0" } }, unknown), false);
});

test("a switch that cannot work says why and shows off", () => {
  const picked = { ...start, renderer: { NATIVE: "1", PT_MODE: "full" } };
  const blocked = lib.engineOf(picked, no, true, "on");
  assert.deepEqual([blocked.native, blocked.tracing], [false, "0"]);
  assert.match(blocked.nativeWhy, /Resizable BAR/);
  assert.doesNotMatch(blocked.nativeWhy + blocked.tracingWhy, /BIOS/);
  assert.match(blocked.nativeMore, /BIOS/);
  assert.match(blocked.tracingWhy, /only with Native/);
  assert.match(lib.engineOf(picked, no, false, "on").tracingWhy, /NVIDIA RTX card and Native/);
  assert.equal(lib.engineOf(picked, yes, false, "on").tracing, "0");
  assert.equal(lib.engineOf({ ...picked, fixes: { LEILA_SAFE_PICTURE: true } }, yes, true, "on").tracing, "0");
  assert.equal(lib.engineOf(picked, yes, true, "on").tracing, "full");
});

test("path tracing asks for what it needs and turns on exactly that", () => {
  const classic = { ...start, upscaler: "fsr", renderer: { NATIVE: "0", GI_SHORT_CYCLE: "0" } };
  const { missing } = lib.engineOf(classic, yes, true, "off");
  assert.deepEqual(missing, ["native", "dlss", "rr"]);
  const on = lib.withTracing(classic, "full", missing);
  assert.deepEqual([on.renderer, on.upscaler], [{ NATIVE: "1", PT_MODE: "full", GI_SHORT_CYCLE: "0" }, "auto"]);
  assert.deepEqual(lib.engineOf(on, yes, true, "on").missing, []);
  assert.deepEqual(lib.withTracing(on, "0", []).renderer, { NATIVE: "1", GI_SHORT_CYCLE: "0" });
  assert.deepEqual(lib.withNative(on, false).renderer, { NATIVE: "0", GI_SHORT_CYCLE: "0" });
  assert.deepEqual(lib.withNative(lib.withNative(on, false), true).renderer, { NATIVE: "1", GI_SHORT_CYCLE: "0" });
});
