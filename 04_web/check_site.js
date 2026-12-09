// drives a headless chromium through the whole page over the devtools protocol and screenshots the running game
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

await send("Runtime.enable");
await send("Page.enable");
const t0 = Date.now();
await send("Page.navigate", { url });

let last = "";
let setupShot = false;
for (;;) {
  await sleep(500);
  const s = await evaluate(`JSON.stringify({ playing: document.querySelector("#setup").hidden === true, model: document.querySelector("#model-status").textContent, analysis: document.querySelector("#analysis-status").textContent, error: document.querySelector("#error").hidden ? "" : document.querySelector("#error").textContent })`);
  if (s === undefined) continue;
  const state = JSON.parse(s);
  const line = `${state.model} | ${state.analysis}${state.error ? " | " + state.error : ""}`;
  if (line !== last) console.log(`${((Date.now() - t0) / 1000).toFixed(1)}s  ${line}`);
  // one picture of the setup screen while the beat is being analyzed
  if (!setupShot && state.analysis.startsWith("analyzing")) {
    const { data } = await send("Page.captureScreenshot", { format: "png" });
    await Deno.writeFile(shot.replace(/\.png$/, "-setup.png"), Uint8Array.from(atob(data), (c) => c.charCodeAt(0)));
    setupShot = true;
  }
  last = line;
  if (state.playing === true || state.error || Date.now() - t0 > 240000) {
    console.log(`${((Date.now() - t0) / 1000).toFixed(1)}s  ${state.playing ? "game running" : state.error ? "stopped on error" : "gave up waiting"}`);
    break;
  }
}
console.log(`page state ${await evaluate("JSON.stringify({ setupHidden: $('setup').hidden, newBeatHidden: $('new-beat').hidden, hasBuffer: !!player.buffer, playing: player.playing, offset: player.offset, waiting: [...channels.keys()], error: $('error').textContent, drop: $('drop-text').textContent })")}`);
console.log(`audio context ${await evaluate("player.ctx && player.ctx.state")}, sample rate ${await evaluate("player.ctx && player.ctx.sampleRate")}`);
const clock1 = await evaluate("player.ctx.currentTime");
await sleep(1000);
console.log(`audio clock ${clock1} then ${await evaluate("player.ctx.currentTime")} a second later, playing ${await evaluate("player.playing")}`);
const adapter = (await send("Runtime.evaluate", { expression: "navigator.gpu.requestAdapter().then(a => JSON.stringify({ vendor: a.info.vendor, architecture: a.info.architecture, device: a.info.device, description: a.info.description }))", awaitPromise: true, returnByValue: true })).result?.value;
console.log(`webgpu adapter ${adapter}`);
// a second analysis of the same beat in the same page shows the cost once kernels are compiled
const againRes = await send("Runtime.evaluate", { expression: "(async () => { const t = performance.now(); await analyzeInWorker(await analysisAudio(player.buffer)); return performance.now() - t; })()", awaitPromise: true, returnByValue: true });
console.log(againRes.exceptionDetails ? `second analysis failed: ${againRes.exceptionDetails.exception?.description}` : `second analysis of the same beat ${(againRes.result.value / 1000).toFixed(2)}s`);
const p1 = await evaluate("position()");
await sleep(3000);
const p2 = await evaluate("position()");
console.log(`audio position ${p1?.toFixed(2)}s then ${p2?.toFixed(2)}s three seconds later`);
const capture = async (path) => {
  const { data } = await send("Page.captureScreenshot", { format: "png" });
  await Deno.writeFile(path, Uint8Array.from(atob(data), (c) => c.charCodeAt(0)));
};
await capture(shot);

// back to setup: the beat should now be in the saved list, and playing it again should skip the analysis
await evaluate("document.querySelector('#new-beat').click()");
await sleep(500);
console.log(`saved beats listed: ${await evaluate("JSON.stringify([...document.querySelectorAll('#saved option')].map((o) => o.textContent))")}`);
await capture(shot.replace(/\.png$/, "-library.png"));
const t1 = Date.now();
await evaluate("document.querySelector('#play-saved').click()");
while (!(await evaluate("document.querySelector('#setup').hidden === true")) && Date.now() - t1 < 60000) await sleep(100);
console.log(`replaying the saved beat took ${((Date.now() - t1) / 1000).toFixed(2)}s, status said: ${await evaluate("document.querySelector('#analysis-status').textContent")}`);
console.log(problems.length ? `console problems:\n  ${[...new Set(problems)].join("\n  ")}` : "no console errors");
ws.close();
