// runs the built wasm analysis under deno (which has webgpu) on the song fixture and compares with analysis.json
// usage from the workspace root: deno run --allow-read 04_web/check_wasm.js <weights> <song.safetensors> <analysis.json> [cpu]
import init, { init as load_model, analyze } from "./output/web/pkg/beat_model.js";

// just enough safetensors to pull one f32 tensor out: an 8 byte header length, a json header, then raw data
const tensor = (bytes, name) => {
  const view = new DataView(bytes.buffer, bytes.byteOffset);
  const len = Number(view.getBigUint64(0, true));
  const header = JSON.parse(new TextDecoder().decode(bytes.subarray(8, 8 + len)));
  const [a, b] = header[name].data_offsets;
  return new Float32Array(bytes.slice(8 + len + a, 8 + len + b).buffer);
};

const [weightsPath, songPath, refPath, mode] = Deno.args;
await init({ module_or_path: await Deno.readFile(new URL("./output/web/pkg/beat_model_bg.wasm", import.meta.url)) });
const t0 = performance.now();
const backend = await load_model(await Deno.readFile(weightsPath), mode !== "cpu");
console.log(`backend ${backend}, model loaded in ${((performance.now() - t0) / 1000).toFixed(2)}s`);
const audio = tensor(await Deno.readFile(songPath), "audio");
const t1 = performance.now();
const result = JSON.parse(await analyze(audio, (done, total) => console.log(`chunk ${done}/${total} at ${((performance.now() - t1) / 1000).toFixed(2)}s`)));
console.log(`analyzed ${result.duration.toFixed(0)}s of audio in ${((performance.now() - t1) / 1000).toFixed(2)}s`);
const ref = JSON.parse(await Deno.readTextFile(refPath));
const worst = (a, b) => Math.max(...a.map((x, i) => Math.abs(x - b[i])));
console.log(`bpm ${result.bpm} vs ${ref.bpm}, start ${result.start.toFixed(2)} vs ${ref.start.toFixed(2)}`);
console.log(`beats ${result.beats.length} vs ${ref.beats.length}, worst offset ${(1000 * worst(result.beats, ref.beats)).toFixed(1)} ms`);
console.log(`downbeats ${result.downbeats.length} vs ${ref.downbeats.length}, worst offset ${(1000 * worst(result.downbeats, ref.downbeats)).toFixed(1)} ms`);
