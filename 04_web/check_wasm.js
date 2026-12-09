// runs the built wasm tracker under deno (which has webgpu) on a beat file, the same calls the page's worker makes,
// and compares the grid with an analysis.json, such as the one the desktop game stored for that beat
// usage from the workspace root: deno run --allow-read 04_web/check_wasm.js <weights> <beat file> <analysis.json> [cpu]
import init, { init as load_model, version, id, decode, analyze } from "./output/web/pkg/beat_model.js";

const [weightsPath, beatPath, refPath, mode] = Deno.args;
await init({ module_or_path: await Deno.readFile(new URL("./output/web/pkg/beat_model_bg.wasm", import.meta.url)) });
const t0 = performance.now();
const backend = await load_model(await Deno.readFile(weightsPath), mode !== "cpu");
console.log(`backend ${backend}, version ${version()}, model loaded in ${((performance.now() - t0) / 1000).toFixed(2)}s`);
const bytes = await Deno.readFile(beatPath);
const t1 = performance.now();
const { rate, channels, samples } = decode(bytes);
console.log(`id ${id(bytes).slice(0, 12)}, decoded ${(samples.length / channels / rate).toFixed(1)}s at ${rate} hz, ${channels} channels in ${((performance.now() - t1) / 1000).toFixed(2)}s`);
const t2 = performance.now();
const result = JSON.parse(await analyze((done, total) => console.log(`chunk ${done}/${total} at ${((performance.now() - t2) / 1000).toFixed(2)}s`)));
console.log(`analyzed ${result.duration.toFixed(0)}s of audio in ${((performance.now() - t2) / 1000).toFixed(2)}s`);
const ref = JSON.parse(await Deno.readTextFile(refPath));
const worst = (a, b) => Math.max(...a.map((x, i) => Math.abs(x - b[i])));
console.log(`id ${ref.id ? (ref.id === id(bytes) ? "matches" : "differs from") : "not in"} the reference`);
console.log(`bpm ${result.bpm} vs ${ref.bpm}, start ${result.start.toFixed(2)} vs ${ref.start.toFixed(2)}, duration ${result.duration.toFixed(2)} vs ${ref.duration.toFixed(2)}`);
console.log(`beats ${result.beats.length} vs ${ref.beats.length}, worst offset ${(1000 * worst(result.beats, ref.beats)).toFixed(1)} ms`);
console.log(`downbeats ${result.downbeats.length} vs ${ref.downbeats.length}, worst offset ${(1000 * worst(result.downbeats, ref.downbeats)).toFixed(1)} ms`);
