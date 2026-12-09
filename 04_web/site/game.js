// the page side of the rhyme game: plays the beat, runs the analysis worker, and feeds the wasm game through the
// functions it imports (see 03_game/src/platform.rs). gl.js from miniquad provides load, miniquad_add_plugin,
// wasm_memory and UTF8ToString as globals.
"use strict";

const MODEL_URL = "beat_this_final0.safetensors";
// the model's real size; when the server compresses it, content-length is the smaller compressed size instead
const MODEL_BYTES = 40.8e6;
const MODEL_CACHE = "rhyme-game-model-v1";
const SCHEMES_KEY = "rhyme-game-schemes";
const ANALYSIS_RATE = 22050;

const $ = (id) => document.getElementById(id);

// text waiting for the game on numbered channels: 0 a new beat's grid json, 1 saved schemes from this browser
const channels = new Map();
try {
  const saved = localStorage.getItem(SCHEMES_KEY);
  if (saved) channels.set(1, new TextEncoder().encode(saved));
} catch (_) {
  // storage can be blocked, the game then starts from the default schemes
}

// the beat plays on a loop through web audio; position is what you hear now, so output latency is taken off
const player = { ctx: null, buffer: null, source: null, startedAt: 0, offset: 0, playing: false };

const latency = () => (player.ctx ? (player.ctx.outputLatency || 0) + (player.ctx.baseLatency || 0) : 0);

const position = () => {
  const d = player.buffer ? player.buffer.duration : 0;
  if (!player.playing || d === 0) return player.offset;
  const t = player.offset + player.ctx.currentTime - player.startedAt - latency();
  return ((t % d) + d) % d;
};

const stopSource = () => {
  if (player.source) {
    player.source.onended = null;
    player.source.stop();
    player.source.disconnect();
    player.source = null;
  }
};

const startAt = (offset) => {
  stopSource();
  const s = player.ctx.createBufferSource();
  s.buffer = player.buffer;
  s.loop = true;
  s.connect(player.ctx.destination);
  s.start(0, offset);
  player.source = s;
  player.startedAt = player.ctx.currentTime;
  player.offset = offset;
  player.playing = true;
};

const pause = () => {
  player.offset = position();
  stopSource();
  player.playing = false;
};

const resume = () => {
  if (!player.buffer) return;
  player.ctx.resume();
  startAt(player.offset);
};

const seek = (t) => {
  player.offset = Math.max(0, Math.min(t, player.buffer ? player.buffer.duration : 0));
  if (player.playing) startAt(player.offset);
};

miniquad_add_plugin({
  name: "rhyme_game",
  version: 1,
  register_plugin: (importObject) => {
    const env = importObject.env;
    env.rg_audio_position = position;
    env.rg_audio_playing = () => (player.playing ? 1 : 0);
    env.rg_audio_pause = pause;
    env.rg_audio_resume = resume;
    env.rg_audio_seek = seek;
    env.rg_message_len = (channel) => (channels.has(channel) ? channels.get(channel).length : -1);
    env.rg_message_take = (channel, ptr) => {
      const bytes = channels.get(channel);
      channels.delete(channel);
      new Uint8Array(wasm_memory.buffer, ptr, bytes.length).set(bytes);
    };
    env.rg_store_schemes = (ptr, len) => {
      try {
        localStorage.setItem(SCHEMES_KEY, UTF8ToString(ptr, len));
      } catch (_) {
        // blocked storage only means the scheme lasts until the tab closes
      }
    };
  },
});

const showError = (message) => {
  $("error").textContent = message;
  $("error").hidden = false;
};

// the model comes from the browser cache when it has been downloaded before, otherwise it streams in with progress
const fetchModel = async (onProgress) => {
  const cache = "caches" in self ? await caches.open(MODEL_CACHE).catch(() => null) : null;
  const cached = cache && (await cache.match(MODEL_URL));
  if (cached) return cached.arrayBuffer();
  const response = await fetch(MODEL_URL);
  if (!response.ok) throw new Error(`model download failed: ${response.status}`);
  const total = response.headers.get("content-encoding") ? MODEL_BYTES : Number(response.headers.get("content-length")) || MODEL_BYTES;
  const reader = response.body.getReader();
  const parts = [];
  let received = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    parts.push(value);
    received += value.length;
    onProgress(received, Math.max(total, received));
  }
  const bytes = new Uint8Array(received);
  parts.reduce((at, p) => (bytes.set(p, at), at + p.length), 0);
  if (cache) await cache.put(MODEL_URL, new Response(bytes.slice(), { headers: { "content-type": "application/octet-stream" } })).catch(() => {});
  return bytes.buffer;
};

const worker = new Worker("worker.js", { type: "module" });
const workerReady = new Promise((resolve, reject) => {
  worker.addEventListener("message", ({ data }) => {
    if (data.type === "ready") resolve(data.backend);
    if (data.type === "error") reject(new Error(data.message));
  });
});

const mb = (n) => (n / 1e6).toFixed(1);

const setupModel = async () => {
  const weights = await fetchModel((got, total) => {
    $("model-status").textContent = `downloading ${mb(got)} / ${mb(total)} MB`;
    $("model-progress").value = got / total;
  });
  $("model-status").textContent = "loading the model";
  $("model-progress").value = 1;
  worker.postMessage({ type: "init", weights }, [weights]);
  const backend = await workerReady;
  $("model-status").textContent = backend === "webgpu" ? "ready, running on your gpu (webgpu)" : "ready, running on your cpu (no webgpu in this browser, so analysis is slower)";
  if (backend !== "webgpu") console.warn(`webgpu unavailable, using the cpu: ${backend}`);
  return backend;
};

const modelReady = setupModel().catch((e) => {
  showError(`could not load the beat tracker: ${e.message}`);
  throw e;
});

// 22050 hz mono, what the beat tracker was trained on; web audio does the downmix and resampling
const analysisAudio = async (buffer) => {
  const offline = new OfflineAudioContext(1, Math.ceil(buffer.duration * ANALYSIS_RATE), ANALYSIS_RATE);
  const src = offline.createBufferSource();
  src.buffer = buffer;
  src.connect(offline.destination);
  src.start();
  return (await offline.startRendering()).getChannelData(0);
};

const analyzeInWorker = (audio) =>
  new Promise((resolve, reject) => {
    const onMessage = ({ data }) => {
      if (data.type === "progress") {
        $("analysis-status").textContent = `analyzing, part ${data.done} of ${data.total}`;
        $("analysis-progress").value = data.done / data.total;
      } else if (data.type === "done" || data.type === "error") {
        worker.removeEventListener("message", onMessage);
        data.type === "done" ? resolve(data.json) : reject(new Error(data.message));
      }
    };
    worker.addEventListener("message", onMessage);
    worker.postMessage({ type: "analyze", audio }, [audio.buffer]);
  });

let busy = false;

const useBeat = async (file) => {
  if (busy || !file) return;
  busy = true;
  $("error").hidden = true;
  $("analysis").hidden = false;
  $("drop-text").textContent = file.name;
  try {
    // the audio context has to come from this click or drop, or the browser keeps it muted
    player.ctx = player.ctx || new AudioContext();
    player.ctx.resume();
    $("analysis-status").textContent = "decoding";
    $("analysis-progress").value = 0;
    const buffer = await player.ctx.decodeAudioData(await file.arrayBuffer());
    const audio = await analysisAudio(buffer);
    $("analysis-status").textContent = "waiting for the beat tracker";
    await modelReady;
    const json = await analyzeInWorker(audio);
    stopSource();
    player.buffer = buffer;
    channels.set(0, new TextEncoder().encode(json));
    startAt(0);
    $("setup").hidden = true;
    $("new-beat").hidden = false;
    $("glcanvas").focus();
  } catch (e) {
    showError(`could not use that file: ${e.message}`);
  } finally {
    busy = false;
  }
};

$("file").addEventListener("change", (e) => useBeat(e.target.files[0]));
const drop = $("drop");
drop.addEventListener("dragover", (e) => (e.preventDefault(), drop.classList.add("over")));
drop.addEventListener("dragleave", () => drop.classList.remove("over"));
drop.addEventListener("drop", (e) => {
  e.preventDefault();
  e.stopPropagation();
  drop.classList.remove("over");
  useBeat(e.dataTransfer.files[0]);
});
$("new-beat").addEventListener("click", () => {
  pause();
  $("file").value = "";
  $("analysis").hidden = true;
  $("setup").hidden = false;
  $("new-beat").hidden = true;
});

// test hook: ?beat=<url> analyzes that file without clicking, for headless checks
const testBeat = new URLSearchParams(location.search).get("beat");
if (testBeat) {
  fetch(testBeat)
    .then((r) => r.blob())
    .then((b) => useBeat(new File([b], testBeat.split("/").pop())));
}

load("rhyme_game.wasm");
