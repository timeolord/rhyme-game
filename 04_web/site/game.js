// the page side of the rhyme game, the browser half of 03_game/src/platform.rs: it keeps the beat library in
// indexeddb, runs beat_model's tracker in worker.js (the same code the desktop runs on a thread), plays the decoded
// beat with web audio, and keeps small settings in local storage. the game draws everything, including the beat menu.
// gl.js from miniquad provides load, miniquad_add_plugin, wasm_memory and UTF8ToString as globals.
"use strict";

const MODEL_URL = "beat_this_final0.safetensors";
// the model's real size; when the server compresses it, content-length is the smaller compressed size instead
const MODEL_BYTES = 40.8e6;
const MODEL_CACHE = "rhyme-game-model-v1";

const $ = (id) => document.getElementById(id);
const params = new URLSearchParams(location.search);
const text = (ptr, len) => UTF8ToString(ptr, len);
const bytesAt = (ptr, len) => new Uint8Array(wasm_memory.buffer, ptr, len).slice();

// what the game reads: channel 0 is a queue of events as json lines, channel 1 the answer to its last rg_stored
const events = [];
let reply = null;
// what was sent, kept short for check_site.js
const sent = [];
const emit = (event) => (sent.push(event.kind === "ready" ? { kind: "ready" } : event), events.push(new TextEncoder().encode(JSON.stringify(event))));
const status = (text, progress = null) => emit({ kind: "status", text, progress });

// the beat loops through web audio; position is what you hear now, so output latency is taken off
const player = { ctx: null, buffer: null, source: null, startedAt: 0, offset: 0, playing: false, listen: null, bus: null, volume: 0.8 };

// the audio graph, made once with the context: the beat goes to the speakers through the volume ("listen"),
// and separately into "bus", which the recorder taps at full level no matter where the volume sits
const ensureGraph = () => {
  player.ctx = player.ctx || new AudioContext();
  if (!player.listen) {
    player.listen = player.ctx.createGain();
    player.listen.gain.value = player.volume;
    player.listen.connect(player.ctx.destination);
    player.bus = player.ctx.createGain();
  }
  player.ctx.resume();
};
// the browser only lets audio start after the visitor has done something, so the context is made on the first click
["pointerdown", "keydown"].forEach((e) => addEventListener(e, ensureGraph, { once: true }));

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
  s.connect(player.listen);
  s.connect(player.bus);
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

const setVolume = (v) => {
  player.volume = v;
  if (player.listen) player.listen.gain.value = v;
};

// small settings: blocked storage only means they last until the tab closes
const stored = (key) => {
  try {
    return localStorage.getItem(key);
  } catch (_) {
    return null;
  }
};
const store = (key, value) => {
  try {
    localStorage.setItem(key, value);
  } catch (_) {
    // nothing to do
  }
};

// the tracker worker, one request at a time; progress messages go to onProgress until the answer comes
const worker = new Worker("worker.js", { type: "module" });
let queue = Promise.resolve();
const ask = (message, transfer = [], onProgress = () => {}) => {
  const answer = queue.then(
    () =>
      new Promise((resolve, reject) => {
        const onMessage = ({ data }) => {
          if (data.type === "progress") return onProgress(data.done, data.total);
          worker.removeEventListener("message", onMessage);
          data.type === "error" ? reject(new Error(data.message)) : resolve(data);
        };
        worker.addEventListener("message", onMessage);
        worker.postMessage(message, transfer);
      }),
  );
  queue = answer.catch(() => {});
  return answer;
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

const mb = (n) => (n / 1e6).toFixed(1);

// how to get webgpu going in the browser this is, since the usual reason for the cpu fallback is that it is switched off
const gpuHelp = (reason) => {
  const ua = navigator.userAgent;
  const linux = /linux/i.test(ua) && !/android/i.test(ua);
  const steps = /firefox/i.test(ua)
    ? "in about:config set dom.webgpu.enabled to true, then restart firefox."
    : /chrome|chromium|edg\//i.test(ua)
      ? `open chrome://flags, enable #enable-unsafe-webgpu${linux ? " and #enable-vulkan" : ""}, then restart the browser.`
      : /safari/i.test(ua)
        ? "webgpu needs safari 26 or newer."
        : "a recent chrome, edge, firefox or safari has it.";
  const why = reason.includes("gpu turned off") ? "you asked for the cpu with ?cpu" : reason.includes("no adapters") ? "the browser did not offer a gpu to this page" : reason.replace(/^cpu: /, "");
  return `${linux ? "on linux most browsers ship webgpu switched off. " : ""}to use your gpu: ${steps} (${why})`;
};

// resolves to the analysis version once the model is loaded
const modelReady = (async () => {
  const weights = await fetchModel((got, total) => status(`downloading the beat tracker, ${mb(got)} / ${mb(total)} MB, once per browser`, got / total));
  status("loading the beat tracker");
  const { backend, version } = await ask({ type: "init", weights, allowGpu: !params.has("cpu") }, [weights]);
  const gpu = backend === "webgpu";
  status(gpu ? "ready, running on your gpu" : `ready, running on your cpu, so analysis is slower. ${gpuHelp(backend)}`);
  if (!gpu) console.warn(`webgpu unavailable, using the cpu: ${backend}`);
  return version;
})();
modelReady.catch((e) => emit({ kind: "failed", text: `could not load the beat tracker: ${e.message}` }));

// the beat library: every beat added is kept in indexeddb with its analysis. "meta" holds the small part (name, date,
// analysis) so listing is cheap, "audio" holds the original file bytes. both are keyed by the sha 256 of the file.
const db = new Promise((resolve, reject) => {
  const open = indexedDB.open("rhyme-game", 1);
  open.onupgradeneeded = () => {
    open.result.createObjectStore("meta", { keyPath: "id" });
    open.result.createObjectStore("audio");
  };
  open.onsuccess = () => resolve(open.result);
  open.onerror = () => reject(open.error);
});

const request = async (stores, mode, fn) => {
  const tx = (await db).transaction(stores, mode);
  const req = fn(...[stores].flat().map((s) => tx.objectStore(s)));
  return new Promise((resolve, reject) => {
    tx.oncomplete = () => resolve(req && req.result);
    tx.onerror = () => reject(tx.error);
    tx.onabort = () => reject(tx.error);
  });
};

const library = {
  list: () => request("meta", "readonly", (m) => m.getAll()),
  meta: (id) => request("meta", "readonly", (m) => m.get(id)),
  audio: (id) => request("audio", "readonly", (a) => a.get(id)),
  save: (meta, bytes) => request(["meta", "audio"], "readwrite", (m, a) => (m.put(meta), bytes ? a.put(bytes, meta.id) : null)),
  remove: (id) => request(["meta", "audio"], "readwrite", (m, a) => (m.delete(id), a.delete(id))),
};

const sendLibrary = async () => {
  const beats = (await library.list().catch(() => [])).sort((a, b) => b.added - a.added);
  emit({ kind: "library", beats: beats.map((b) => ({ id: b.id, name: b.name, duration: b.duration ?? null })) });
};

// interleaved samples from the worker into an audio buffer
const toBuffer = ({ rate, channels, samples }) => {
  const frames = Math.floor(samples.length / channels);
  const buffer = player.ctx.createBuffer(channels, frames, rate);
  for (let c = 0; c < channels; c++) {
    const plane = new Float32Array(frames);
    for (let i = 0; i < frames; i++) plane[i] = samples[i * channels + c];
    buffer.copyToChannel(plane, c);
  }
  return buffer;
};

let busy = false;

// decode the bytes in the worker, reuse the stored grid when this exact analysis made it, otherwise analyze and
// store, then start playing and hand the grid to the game. the same steps as open() in platform.rs
const openBytes = async (bytes, name) => {
  if (busy) return;
  busy = true;
  try {
    ensureGraph();
    if (recording.recorder) recording.recorder.stop();
    status(`decoding ${name}`);
    const decoded = await ask({ type: "decode", bytes: bytes.slice(0) });
    const known = await library.meta(decoded.id).catch(() => null);
    const version = await modelReady;
    const json =
      known && known.version === version
        ? known.analysis
        : (await ask({ type: "analyze" }, [], (done, total) => status(`analyzing ${name}, part ${done} of ${total}`, done / total))).json;
    const buffer = toBuffer(decoded);
    const meta = { id: decoded.id, name: known ? known.name : name, added: Date.now(), size: bytes.byteLength, duration: buffer.duration, version, analysis: json };
    await library.save(meta, known ? null : bytes).catch((e) => console.warn(`could not keep the beat: ${e}`));
    if (!known && navigator.storage && navigator.storage.persist) navigator.storage.persist().catch(() => {});
    await sendLibrary();
    pause();
    player.buffer = buffer;
    startAt(0);
    emit({ kind: "ready", id: decoded.id, json });
    $("top-bar").hidden = false;
  } catch (e) {
    emit({ kind: "failed", text: `could not use ${name}: ${e.message}` });
  } finally {
    busy = false;
  }
};

const openStored = async (id) => {
  const meta = await library.meta(id).catch(() => null);
  const bytes = meta && (await library.audio(id).catch(() => null));
  bytes ? openBytes(bytes, meta.name) : emit({ kind: "failed", text: "that beat is no longer stored" });
};

const stem = (filename) => filename.replace(/\.[^.]+$/, "");

$("file").addEventListener("change", async (e) => {
  const file = e.target.files[0];
  e.target.value = "";
  if (file) openBytes(await file.arrayBuffer(), stem(file.name));
});

miniquad_add_plugin({
  name: "rhyme_game",
  version: 2,
  register_plugin: (importObject) => {
    const env = importObject.env;
    env.rg_audio_position = position;
    env.rg_audio_playing = () => (player.playing ? 1 : 0);
    env.rg_audio_pause = pause;
    env.rg_audio_resume = resume;
    env.rg_audio_seek = seek;
    env.rg_audio_volume = setVolume;
    env.rg_message_len = (channel) => (channel === 0 ? (events.length ? events[0].length : -1) : reply ? reply.length : -1);
    env.rg_message_take = (channel, ptr) => {
      const bytes = channel === 0 ? events.shift() : reply;
      if (channel === 1) reply = null;
      new Uint8Array(wasm_memory.buffer, ptr, bytes.length).set(bytes);
    };
    env.rg_stored = (ptr, len) => {
      const value = stored(text(ptr, len));
      reply = value === null ? null : new TextEncoder().encode(value);
    };
    env.rg_store = (kp, kl, vp, vl) => store(text(kp, kl), text(vp, vl));
    env.rg_beats_open = (ptr, len) => openStored(text(ptr, len));
    // the click that got here was a moment ago, which still counts as the visitor asking for the file chooser
    env.rg_beats_add = () => $("file").click();
    env.rg_beats_add_file = (np, nl, bp, bl) => openBytes(bytesAt(bp, bl).buffer, stem(text(np, nl)));
    env.rg_beats_remove = (ptr, len) => library.remove(text(ptr, len)).catch(() => {}).then(sendLibrary);
  },
});

sendLibrary();

// test hook: ?beat=<url> adds that file without clicking, for headless checks
const testBeat = params.get("beat");
if (testBeat) {
  fetch(testBeat)
    .then((r) => r.arrayBuffer())
    .then((b) => openBytes(b, stem(testBeat.split("/").pop())));
}

// recording: your microphone mixed with the beat, as audio only or with the game canvas as video. the mic is taken
// raw (no echo cancellation, noise suppression or auto gain, they mangle rapping), so headphones keep the beat out of it.
// your voice reaches the recorder later than the beat did, by the time the beat takes to reach your ears plus the
// time your voice takes to come in through the mic, so the beat going into the recording is delayed by exactly that
const recording = { recorder: null, mic: null, chunks: [], started: 0, timer: 0, kind: "" };

const pickType = (types) => types.find((t) => MediaRecorder.isTypeSupported(t)) || "";

const startRecording = async (kind) => {
  try {
    ensureGraph();
    const ctx = player.ctx;
    recording.mic = await navigator.mediaDevices.getUserMedia({ audio: { echoCancellation: false, noiseSuppression: false, autoGainControl: false } });
    const track = recording.mic.getAudioTracks()[0];
    const inputLatency = (track.getSettings && track.getSettings().latency) || 0.01;
    const out = ctx.createMediaStreamDestination();
    const delay = ctx.createDelay(1);
    delay.delayTime.value = Math.min(0.9, latency() + inputLatency);
    // the beat sits a little under the voice, and a limiter catches the peaks so the sum never clips
    const beatLevel = ctx.createGain();
    beatLevel.gain.value = 0.7;
    const limiter = new DynamicsCompressorNode(ctx, { threshold: -3, knee: 0, ratio: 20, attack: 0.002, release: 0.1 });
    player.bus.connect(delay).connect(beatLevel).connect(limiter);
    ctx.createMediaStreamSource(recording.mic).connect(limiter);
    limiter.connect(out);
    recording.nodes = [delay, beatLevel, limiter, out];
    const stream = kind === "video" ? new MediaStream([...$("glcanvas").captureStream(60).getVideoTracks(), ...out.stream.getAudioTracks()]) : out.stream;
    const mimeType =
      kind === "video"
        ? pickType(["video/webm;codecs=vp9,opus", "video/webm;codecs=vp8,opus", "video/webm", "video/mp4"])
        : pickType(["audio/webm;codecs=opus", "audio/ogg;codecs=opus", "audio/webm", "audio/mp4"]);
    recording.recorder = new MediaRecorder(stream, mimeType ? { mimeType } : {});
    recording.chunks = [];
    recording.kind = kind;
    recording.recorder.ondataavailable = (e) => e.data.size && recording.chunks.push(e.data);
    recording.recorder.onstop = saveRecording;
    recording.recorder.start(1000);
    recording.started = Date.now();
    recording.timer = setInterval(showRecording, 250);
    showRecording();
  } catch (e) {
    stopTracks();
    alert(`could not start recording: ${e.message}`);
  }
};

const stopTracks = () => {
  if (recording.mic) recording.mic.getTracks().forEach((t) => t.stop());
  (recording.nodes || []).forEach((n) => n.disconnect());
  player.bus && recording.nodes && player.bus.disconnect(recording.nodes[0]);
  recording.mic = null;
  recording.nodes = null;
};

// browsers write webm recordings without a duration, so players show no length and seek badly. this adds one to the
// segment info: find the Info element (id 15 49 a9 66), append a Duration (id 44 89, float64 in milliseconds at the
// default timecode scale), and rewrite Info's size as an 8 byte vint. the segment's own size is "unknown" in these
// files, so nothing above Info needs touching
const withDuration = async (blob, ms) => {
  const bytes = new Uint8Array(await blob.arrayBuffer());
  const find = (seq, from = 0) => {
    for (let i = from; i < Math.min(bytes.length, 65536) - seq.length; i++) if (seq.every((b, k) => bytes[i + k] === b)) return i;
    return -1;
  };
  const info = find([0x15, 0x49, 0xa9, 0x66]);
  if (info < 0) return blob;
  const first = bytes[info + 4];
  const len = Math.clz32(first) - 23;
  if (len < 1 || len > 8) return blob;
  const size = [...bytes.subarray(info + 5, info + 4 + len)].reduce((v, b) => v * 256 + b, first & (0xff >> len));
  const start = info + 4 + len;
  const content = bytes.subarray(start, start + size);
  // already has one, leave it
  if ([...content.keys()].some((i) => content[i] === 0x44 && content[i + 1] === 0x89)) return blob;
  const duration = new Uint8Array(11);
  duration.set([0x44, 0x89, 0x88]);
  new DataView(duration.buffer).setFloat64(3, ms);
  const newSize = size + duration.length;
  const header = new Uint8Array(12);
  header.set([0x15, 0x49, 0xa9, 0x66, 0x01]);
  [...Array(7)].forEach((_, k) => (header[5 + k] = Math.floor(newSize / 256 ** (6 - k)) % 256));
  return new Blob([bytes.subarray(0, info), header, content, duration, bytes.subarray(start + size)], { type: blob.type });
};

// the finished file downloads straight away, named by kind and time
const saveRecording = async () => {
  clearInterval(recording.timer);
  stopTracks();
  const type = recording.recorder.mimeType || recording.chunks[0]?.type || "";
  const ext = type.includes("mp4") ? (recording.kind === "video" ? "mp4" : "m4a") : type.includes("ogg") ? "ogg" : "webm";
  const raw = new Blob(recording.chunks, { type });
  const blob = ext === "webm" ? await withDuration(raw, Date.now() - recording.started) : raw;
  const a = Object.assign(document.createElement("a"), { href: URL.createObjectURL(blob), download: `rhyme-game-${recording.kind}-${new Date().toISOString().slice(0, 19).replace(/[:T]/g, "-")}.${ext}` });
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 10000);
  recording.recorder = null;
  showRecording();
};

const showRecording = () => {
  const on = !!recording.recorder;
  const secs = Math.floor((Date.now() - recording.started) / 1000);
  const time = `${Math.floor(secs / 60)}:${String(secs % 60).padStart(2, "0")}`;
  [["audio", "record-audio"], ["video", "record-video"]].forEach(([kind, id]) => {
    const mine = on && recording.kind === kind;
    $(id).textContent = mine ? `stop ${time}` : `record ${kind}`;
    $(id).classList.toggle("recording", mine);
    $(id).disabled = on && !mine;
  });
};

["audio", "video"].forEach((kind) =>
  $(`record-${kind}`).addEventListener("click", () => (recording.recorder ? recording.recorder.stop() : startRecording(kind))),
);

// typing a scheme name in the editor goes to the canvas; without this, firefox treats the letters as a search of
// the page. gl.js has already read the character through its own handler by the time this runs
$("glcanvas").addEventListener("keypress", (e) => e.preventDefault());

load("rhyme_game.wasm");
