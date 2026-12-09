// drives chromium through the whole page over the devtools protocol: a test beat gets added, analyzed and played, then
// the game's own beat menu is clicked to replay it from the library. prints timings and saves screenshots
// usage: deno run --allow-net --allow-write 04_web/check_site.js <debug port> <page url> <screenshot.png>
const [port, url, shot] = Deno.args;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

const target = await (async () => {
  for (let i = 0; i < 100; i++) {
    try {
      const page = (await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find((t) => t.type === "page");
      if (page) return page;
    } catch (_) {
      // chromium is still starting
    }
    await sleep(200);
  }
  throw new Error("chromium never came up");
})();

const ws = new WebSocket(target.webSocketDebuggerUrl);
await new Promise((r) => (ws.onopen = r));
const pending = new Map();
const problems = [];
let next = 0;
ws.onmessage = ({ data }) => {
  const m = JSON.parse(data);
  if (m.id !== undefined) pending.get(m.id)?.(m.result ?? { error: m.error });
  if (m.method === "Runtime.consoleAPICalled" && ["error", "warning"].includes(m.params.type)) problems.push(m.params.args.map((a) => a.value ?? a.description).join(" "));
  if (m.method === "Runtime.exceptionThrown") problems.push(m.params.exceptionDetails.exception?.description ?? m.params.exceptionDetails.text);
};
const send = (method, params = {}) => new Promise((r) => (pending.set(++next, r), ws.send(JSON.stringify({ id: next, method, params }))));
const evaluate = async (expr) => (await send("Runtime.evaluate", { expression: expr, returnByValue: true })).result?.value;
const capture = async (path) => {
  const { data } = await send("Page.captureScreenshot", { format: "png" });
  await Deno.writeFile(path, Uint8Array.from(atob(data), (c) => c.charCodeAt(0)));
};
const click = async (x, y) => {
  for (const type of ["mousePressed", "mouseReleased"]) await send("Input.dispatchMouseEvent", { type, x, y, button: "left", clickCount: 1 });
};
const since = (t) => `${((Date.now() - t) / 1000).toFixed(1)}s`;

// prints every event the page sends the game until one of the given kinds shows up
const waitFor = async (kinds, t0, limit = 240000, from = null) => {
  let seen = from ?? (await evaluate("sent.length"));
  let menuShot = false;
  while (Date.now() - t0 < limit) {
    await sleep(250);
    const fresh = JSON.parse((await evaluate(`JSON.stringify(sent.slice(${seen}))`)) ?? "[]");
    seen += fresh.length;
    for (const e of fresh) {
      console.log(`${since(t0)}  ${e.kind}${e.text ? ": " + e.text : ""}${e.beats ? ": " + e.beats.map((b) => b.name).join(", ") : ""}`);
      if (!menuShot && e.kind === "status" && e.text.startsWith("analyzing")) {
        await capture(shot.replace(/\.png$/, "-menu.png"));
        menuShot = true;
      }
      if (kinds.includes(e.kind)) return e.kind;
    }
  }
  return "timeout";
};

await send("Runtime.enable");
await send("Page.enable");
const t0 = Date.now();
await send("Page.navigate", { url });
await sleep(500);
const first = await waitFor(["ready", "failed"], t0, 240000, 0);
console.log(`${since(t0)}  ${first === "ready" ? "game running" : first === "failed" ? "stopped on error" : "gave up waiting"}`);
console.log(`audio context ${await evaluate("player.ctx && player.ctx.state")}, sample rate ${await evaluate("player.ctx && player.ctx.sampleRate")}, beat ${await evaluate("player.buffer && player.buffer.duration.toFixed(1)")}s at ${await evaluate("player.buffer && player.buffer.sampleRate")} hz`);
const adapter = (await send("Runtime.evaluate", { expression: "navigator.gpu.requestAdapter().then(a => JSON.stringify({ vendor: a.info.vendor, architecture: a.info.architecture, description: a.info.description }))", awaitPromise: true, returnByValue: true })).result?.value;
console.log(`webgpu adapter ${adapter}`);
console.log(`library ids ${await send("Runtime.evaluate", { expression: "library.list().then((l) => JSON.stringify(l.map((b) => [b.id.slice(0, 8), b.name])))", awaitPromise: true, returnByValue: true }).then((r) => r.result?.value)}`);
console.log(`stored grid ${await send("Runtime.evaluate", { expression: "library.list().then((l) => { const a = JSON.parse(l[0].analysis); return JSON.stringify({ covers_the_beat: Math.abs(a.duration - player.buffer.duration) < 0.1, bpm: a.bpm, start: a.start, duration: a.duration, beats: a.beats.length, downbeats: a.downbeats.length, first: a.beats.slice(0, 4) }); })", awaitPromise: true, returnByValue: true }).then((r) => r.result?.value)}`);
const timing = await send("Runtime.evaluate", { expression: "(async () => { const bytes = await library.audio((await library.list())[0].id); const t = performance.now(); await ask({ type: 'decode', bytes: bytes.slice(0) }); const d = performance.now(); await ask({ type: 'analyze' }); return [d - t, performance.now() - d]; })()", awaitPromise: true, returnByValue: true });
console.log(timing.exceptionDetails ? `timing failed: ${timing.exceptionDetails.exception?.description}` : `decode ${(timing.result.value[0] / 1000).toFixed(2)}s, resample and analyze ${(timing.result.value[1] / 1000).toFixed(2)}s`);
// a second analysis of the same beat in the same page shows the cost once kernels are compiled
const again = await send("Runtime.evaluate", { expression: "(async () => { const t = performance.now(); await ask({ type: 'analyze' }); return performance.now() - t; })()", awaitPromise: true, returnByValue: true });
console.log(again.exceptionDetails ? `second analysis failed: ${again.exceptionDetails.exception?.description}` : `second analysis of the same beat ${(again.result.value / 1000).toFixed(2)}s`);
const p1 = await evaluate("position()");
await sleep(3000);
const p2 = await evaluate("position()");
console.log(`audio position ${p1?.toFixed(2)}s then ${p2?.toFixed(2)}s three seconds later`);
await capture(shot);

// the game's beats button, then the first row of its menu (positions from 03_game/src/ui.rs at this window size)
await click(40, 30);
await sleep(500);
await capture(shot.replace(/\.png$/, "-library.png"));
const width = await evaluate("innerWidth");
const t1 = Date.now();
await click(Math.max(16, (width - 640) / 2) + 100, 254);
const second = await waitFor(["ready", "failed"], t1, 60000);
console.log(`replaying from the game's beat menu: ${second} after ${since(t1)}`);
console.log(problems.length ? `console problems:\n  ${[...new Set(problems)].join("\n  ")}` : "no console errors");
ws.close();
