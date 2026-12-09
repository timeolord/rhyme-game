# 04_web - the game in the browser

One job: run the whole thing at www.melkyway.ca/rhyme-game, with beat analysis done in the visitor's browser so uploads never leave their machine. It is served by GitHub Pages from this repo's `gh-pages` branch: project pages share the user site's custom domain, so `~/website` needs no changes.

## Plan
1. Spike, done: export Beat This to onnx and check it against pytorch. Result below.
2. Analysis on wgpu, done natively: `beat_model/` is beat this rebuilt on burn (`src/lib.rs`) plus the whole pipeline after it (`src/analysis.rs`: log mel with realfft, chunked model run, peak picking, then the octave fix, downbeat smoothing, bpm fit and start detection from `../01_analyze/analyze.py`). It runs on wgpu, with burn's flex cpu backend as the fallback for browsers without WebGPU. The full model downloads once during setup as `beat_this_final0.safetensors` (40.8 MB, half precision).
2b. Analysis as wasm, done: `04_web/build_wasm.fish` builds `beat_model` (`src/web.rs`: `init(weights)` then `analyze(audio, progress)`) into `output/web/pkg`. It is meant for a web worker; the page decodes and resamples the upload to 22050 hz mono with the Web Audio API and hands the samples over.
3. Game and page, done: `../03_game` builds for `wasm32-unknown-unknown` with macroquad's `gl.js` loader. `src/platform.rs` swaps kira and files for functions the page provides: audio position, pause, resume and seek, three text channels (0 a new beat's grid json, 1 the player's own saved schemes, 2 the scheme picked last time), and saving both to browser storage. Only the player's own schemes are stored and they are merged over the templates at startup, so templates added later still show up. The page is `site/`: `game.js` plays the beat with web audio (position minus output latency), downloads the model once into the browser cache, decodes and resamples the beat, and runs the analysis in `worker.js`. Every beat used is kept in indexeddb with its analysis, keyed by the file's sha 256, and offered in a dropdown next time; stored analyses carry a version that `build_site.fish` stamps from a hash of the analysis wasm and the model, so they redo themselves when either changes. When webgpu is missing the page says why and how to switch it on for that browser (on linux most browsers ship it off). `?cpu` forces the cpu fallback, which is built with wasm simd.
4. Publish: `04_web/deploy.fish` builds the site and commits it to the `gh-pages` branch through a temporary worktree, `--push` sends it to GitHub. Pages has to be pointed at `gh-pages` once in the repo settings.

## Inputs
- Working (this run): a decoded beat, `../01_analyze/output/<name>/audio.wav` for checking
- Reference (every run): `../02_corpus/output/rhymes.json`, `../_shared/schemes.txt`, `../_shared/game_rules.md`

Do NOT load: `../beats/`, the python analysis internals beyond what step 2 mirrors.

## Process
1. Run `python 04_web/export_weights.py final0 <wav> [f32]` from the root. It writes the weights (`output/beat_this_final0.safetensors`, or `_f32`) with batch norms folded and the mel filterbank included, plus `output/fixture.safetensors` (one spectrogram chunk and pytorch's logits) and `output/song.safetensors` (the wav at 22050 hz mono).
2. Check the port: in `04_web/beat_model`, `cargo run --release --bin check -- <weights> ../output/fixture.safetensors <wgpu|flex>` compares one chunk's logits, and `cargo run --release --bin song -- <weights> ../output/song.safetensors <analysis.json> <wgpu|flex>` compares the whole song's grid with `01_analyze`'s.
3. Build the whole site with `04_web/build_site.fish` into `output/web`, then check it with `04_web/check_site.fish <01_analyze output name> <screenshot.png>`: chromium on a virtual display loads the page with that beat, the script prints each setup step with timings, the audio clock, a second analysis time and any console errors, and saves screenshots of the setup screen and the running game. Headless chromium is no good for this: its webgpu is swiftshader on the cpu, and with vulkan forced on its workers see no adapter and webgl breaks.
4. Check the wasm build alone: `deno run --allow-read 04_web/check_wasm.js <weights> 04_web/output/song.safetensors <analysis.json>` runs it on deno's webgpu.
5. The onnx spike is kept for reference: `python 04_web/export_onnx.py <final0|small0> <wav>`. It writes `output/beat_this_<checkpoint>.onnx` and `output/logmel.onnx`, then checks spectrogram, logits and final beats against pytorch on the wav.
6. torch cannot export torchaudio's complex stft, so `LogMelPlain` rebuilds the log mel from a strided conv with a hann windowed dft basis; `normalized="frame_length"` means dividing by sqrt(n_fft), not by the window energy.

## Outputs
- `output/beat_this_final0.onnx` (83 MB), `output/beat_this_small0.onnx` (10.6 MB), `output/logmel.onnx` (4.5 MB, almost all of it the dft basis)

## Check
Burn port on SPIN THE BLOCK (231 s): with f32 weights the logits match pytorch within 5e-5 on wgpu and flex, and the whole song's grid is identical to `01_analyze` (482 beats, 121 downbeats, 125 bpm, start 7.72 s). With the f16 download the counts, bpm and start are the same and the worst beat is one 20 ms frame off. Whole song on wgpu: 2.1 s with f16. One chunk on flex: 5.9 s. As wasm on deno's webgpu: the same grid as native f16 in 13.8 s, about 1.6 s per chunk (to measure again in chrome). The wasm module is 15.5 MB before compression. In chromium on the nvidia gpu: SPIN THE BLOCK analyzed in about 13 s on a first visit and 11 s warm, replaying it from the beat library takes 0.5 s, no console errors. The cpu fallback under deno: 375 s for that song without simd, 149 s with it, same grid.

Onnx spike: the export script prints `identical: True` when onnxruntime gives the same beats and downbeats as pytorch. Spike on SPIN THE BLOCK (231 s): both checkpoints identical to pytorch; onnxruntime cpu took 7.6 s for final0 and 5.1 s for small0. small0 agrees with final0 on tempo (125 bpm, beats a frame apart) but only 76% of its downbeats land within 70 ms of final0's.
