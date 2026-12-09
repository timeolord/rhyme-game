// the page side of the rhyme game: plays the beat, runs the analysis worker, and feeds the wasm game through the
// functions it imports (see 03_game/src/platform.rs). gl.js from miniquad provides load, miniquad_add_plugin,
// wasm_memory and UTF8ToString as globals.
"use strict";

const MODEL_URL = "beat_this_final0.safetensors";
// the model's real size; when the server compresses it, content-length is the smaller compressed size instead
const MODEL_BYTES = 40.8e6;
const MODEL_CACHE = "rhyme-game-model-v1";
// stamped by 04_web/build_site.fish from the analysis wasm and the model, so stored analyses redo themselves when either changes
const ANALYSIS_VERSION = "__ANALYSIS_VERSION__";
const SCHEMES_KEY = "rhyme-game-schemes";
const CHOICE_KEY = "rhyme-game-scheme";
const ANALYSIS_RATE = 22050;

const $ = (id) => document.getElementById(id);

// text waiting for the game on numbered channels: 0 a new beat's grid json, 1 the player's own saved schemes,
// 2 the name of the scheme picked last time
const channels = new Map();
try {
  [[1, SCHEMES_KEY], [2, CHOICE_KEY]].forEach(([channel, key]) => {
    const saved = localStorage.getItem(key);
    if (saved) channels.set(channel, new TextEncoder().encode(saved));
  });
} catch (_) {
  // storage can be blocked, the game then starts from the templates
}

const remember = (key, ptr, len) => {
  try {
    localStorage.setItem(key, UTF8ToString(ptr, len));
  } catch (_) {
    // blocked storage only means it lasts until the tab closes
  }
};

// the beat plays on a loop through web audio; position is what you hear now, so output latency is taken off
const player = { ctx: null, buffer: null, source: null, startedAt: 0, offset: 0, playing: false, listen: null, bus: null };
const VOLUME_KEY = "rhyme-game-volume";

// the audio graph, made once with the context: the beat goes to the speakers through the volume control ("listen"),
// and separately into "bus", which the recorder taps at full level no matter where the volume slider sits
const ensureGraph = () => {
  player.ctx = player.ctx || new AudioContext();
  if (!player.listen) {
    player.listen = player.ctx.createGain();
    player.listen.gain.value = Number($("volume").value);
    player.listen.connect(player.ctx.destination);
    player.bus = player.ctx.createGain();
  }
  player.ctx.resume();
};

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
    env.rg_store_schemes = (ptr, len) => remember(SCHEMES_KEY, ptr, len);
    env.rg_store_choice = (ptr, len) => remember(CHOICE_KEY, ptr, len);
  },
});

const showError = (message) => {
  $("error").textContent = message;
  $("error").hidden = !message;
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
const params = new URLSearchParams(location.search);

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

const setupModel = async () => {
  const weights = await fetchModel((got, total) => {
    $("model-status").textContent = `downloading ${mb(got)} / ${mb(total)} MB`;
    $("model-progress").value = got / total;
  });
  $("model-status").textContent = "loading the model";
  $("model-progress").value = 1;
  worker.postMessage({ type: "init", weights, allowGpu: !params.has("cpu") }, [weights]);
  const backend = await workerReady;
  const gpu = backend === "webgpu";
  $("model-status").textContent = gpu ? "ready, running on your gpu (webgpu)" : "ready, running on your cpu, so analysis is slower";
  $("gpu-help").textContent = gpu ? "" : gpuHelp(backend);
  $("gpu-help").hidden = gpu;
  if (!gpu) console.warn(`webgpu unavailable, using the cpu: ${backend}`);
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

const sha256 = async (bytes) => [...new Uint8Array(await crypto.subtle.digest("SHA-256", bytes))].map((b) => b.toString(16).padStart(2, "0")).join("");

const refreshLibrary = async () => {
  const beats = (await library.list().catch(() => [])).sort((a, b) => b.added - a.added);
  const select = $("saved");
  select.replaceChildren(...beats.map((b) => Object.assign(document.createElement("option"), { value: b.id, textContent: `${b.name}  (${Math.floor(b.duration / 60)}:${String(Math.floor(b.duration % 60)).padStart(2, "0")})` })));
  $("library").hidden = beats.length === 0;
};

let busy = false;

// decode the bytes, reuse the stored analysis when it was made by this exact analysis build, otherwise analyze and
// store, then hand the grid to the game and start playing
const playBytes = async (bytes, name) => {
  if (busy) return;
  busy = true;
  showError("");
  $("analysis").hidden = false;
  try {
    // the audio context has to come from this click or drop, or the browser keeps it muted
    ensureGraph();
    $("analysis-status").textContent = "decoding";
    $("analysis-progress").value = 0;
    const id = await sha256(bytes);
    const known = await library.meta(id).catch(() => null);
    const buffer = await player.ctx.decodeAudioData(bytes.slice(0));
    const fresh = known && known.version === ANALYSIS_VERSION;
    const json = fresh
      ? known.analysis
      : await (async () => {
          const audio = await analysisAudio(buffer);
          $("analysis-status").textContent = "waiting for the beat tracker";
          await modelReady;
          return analyzeInWorker(audio);
        })();
    const meta = { id, name: known ? known.name : name, added: Date.now(), size: bytes.byteLength, duration: buffer.duration, version: ANALYSIS_VERSION, analysis: json };
    await library.save(meta, known ? null : bytes).catch((e) => console.warn(`could not keep the beat: ${e}`));
    if (!known && navigator.storage && navigator.storage.persist) navigator.storage.persist().catch(() => {});
    refreshLibrary();
    stopSource();
    player.buffer = buffer;
    channels.set(0, new TextEncoder().encode(json));
    startAt(0);
    $("setup").hidden = true;
    $("top-bar").hidden = false;
    $("glcanvas").focus();
  } catch (e) {
    showError(`could not use that beat: ${e.message}`);
  } finally {
    busy = false;
  }
};

const useFile = async (file) => {
  if (!file) return;
  $("drop-text").textContent = file.name;
  playBytes(await file.arrayBuffer(), file.name.replace(/\.[^.]+$/, ""));
};

$("play-saved").addEventListener("click", async () => {
  const id = $("saved").value;
  const meta = id && (await library.meta(id));
  const bytes = meta && (await library.audio(id));
  bytes ? playBytes(bytes, meta.name) : showError("that beat is no longer stored");
});
$("remove-saved").addEventListener("click", async () => {
  const id = $("saved").value;
  if (id) await library.remove(id);
  refreshLibrary();
});
$("file").addEventListener("change", (e) => useFile(e.target.files[0]));
const drop = $("drop");
drop.addEventListener("dragover", (e) => (e.preventDefault(), drop.classList.add("over")));
drop.addEventListener("dragleave", () => drop.classList.remove("over"));
drop.addEventListener("drop", (e) => {
  e.preventDefault();
  e.stopPropagation();
  drop.classList.remove("over");
  useFile(e.dataTransfer.files[0]);
});
$("new-beat").addEventListener("click", () => {
  if (recording.recorder) recording.recorder.stop();
  pause();
  $("file").value = "";
  $("drop-text").textContent = "choose an audio file, or drop one here";
  $("analysis").hidden = true;
  $("setup").hidden = false;
  $("top-bar").hidden = true;
});
refreshLibrary();

// test hook: ?beat=<url> uses that file without clicking, for headless checks
const testBeat = params.get("beat");
if (testBeat) {
  fetch(testBeat)
    .then((r) => r.blob())
    .then((b) => useFile(new File([b], testBeat.split("/").pop())));
}

// volume only changes what you hear, it is remembered between visits
try {
  const saved = localStorage.getItem(VOLUME_KEY);
  if (saved !== null) $("volume").value = saved;
} catch (_) {
  // no storage, the slider starts at its default
}
$("volume").addEventListener("input", () => {
  if (player.listen) player.listen.gain.value = Number($("volume").value);
  try {
    localStorage.setItem(VOLUME_KEY, $("volume").value);
  } catch (_) {
    // the volume just won't be remembered
  }
});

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
