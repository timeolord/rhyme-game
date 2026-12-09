# 04_web - the game in the browser

One job: run the whole thing at www.melkyway.ca/rhyme-game, with beat analysis done in the visitor's browser so uploads never leave their machine. It is served by GitHub Pages from this repo's `gh-pages` branch: project pages share the user site's custom domain, so `~/website` needs no changes.

The browser build and the desktop build are one codebase. The game (`../03_game`) and the tracker (`../01_analyze/beat_model`) are the same rust on both; this folder only holds what the browser forces to be different: the page that hosts the wasm, keeps the library in indexeddb, runs the tracker in a worker, plays audio with web audio, and records. If the browser can't do something, the desktop doesn't get its own way of doing it either.

## Plan
1. Spike, done: export Beat This to onnx and check it against pytorch. Kept for reference, result below.
2. Analysis on wgpu, done: now `../01_analyze/beat_model`, see its CONTEXT.md.
3. Game and page, done: `../03_game` builds for `wasm32-unknown-unknown` with macroquad's `gl.js` loader. `src/platform.rs` in the game is the whole contract with the page (`rg_*` imports): audio position, pause, resume, seek and volume; open, add, add a dropped file and remove a beat; read and write a small setting; and an event queue back to the game (library, status, ready, failed as json lines).
4. Unified with the desktop, done 2026-12-09: the page's setup screen is gone, the game draws the beat menu, the model download progress and the gpu help on both builds; the worker decodes with the shared rust decoder instead of `decodeAudioData`, and the page plays the samples it gets back.
5. Publish: pushing `main` publishes the site by itself, through `_tools/hooks/pre-push` (the flake's dev shell sets `core.hooksPath` to `_tools/hooks`). The hook stops the push when the site doesn't build, or when the checkout isn't exactly the main being pushed; `git push --no-verify` skips it. By hand, `04_web/deploy.fish` builds the site and commits it to the `gh-pages` branch through a temporary worktree, `--push` sends it to GitHub. Pages has to be pointed at `gh-pages` once in the repo settings.

## Inputs
- Working (this run): a beat file for checking, any of `../beats/`
- Reference (every run): `../01_analyze/output/beat_this_final0.safetensors`, `../02_corpus/output/rhymes.json`, `../_shared/schemes.txt`

Do NOT load: `../01_analyze/beat_model` internals beyond `src/web.rs`, the game's code beyond `src/platform.rs`.

## Process
1. The page is `site/`. `game.js`: downloads the model once into the browser cache (status events with progress), keeps every beat in indexeddb (meta with the grid, and the original bytes, keyed by the sha 256 the tracker computes), asks `worker.js` to decode and, when the stored grid's version differs, analyze, then builds an audio buffer from the decoded samples and plays it on a loop (position minus output latency). When webgpu is missing the status says why and how to switch it on (on linux most browsers ship it off); `?cpu` forces the cpu fallback, built with wasm simd. Recording stays page html (`top-bar` in `index.html`): record audio / record video take the mic raw (headphones expected) mixed with the beat, delayed by output plus input latency so the voice lands where it was rapped, through a limiter; video is the game canvas; webm files get a duration patched into their header. `?beat=<url>` adds that file without clicking, for checks.
2. Build the whole site with `04_web/build_site.fish` into `output/web` (it runs `build_wasm.fish` for the tracker).
3. Check it with `04_web/check_site.fish <beat file> <screenshot.png>`: chromium on a virtual display loads the page with that beat, prints every event the page sends the game with timings, the stored grid (it must cover the whole beat), decode and analysis times, the audio clock, then clicks the game's own beats button and first menu row to replay from the library, and saves screenshots of the menu during analysis, the running game and the menu. Headless chromium is no good for this: its webgpu is swiftshader on the cpu, and with vulkan forced on its workers see no adapter and webgl breaks.
4. Check the wasm tracker alone: `deno run --allow-read 04_web/check_wasm.js <weights> <beat file> <analysis.json>`, see `../01_analyze/CONTEXT.md`.
5. The onnx spike: `python 04_web/export_onnx.py <final0|small0> <wav>` writes `output/beat_this_<checkpoint>.onnx` and `output/logmel.onnx`, then checks spectrogram, logits and final beats against pytorch. torch cannot export torchaudio's complex stft, so `LogMelPlain` rebuilds the log mel from a strided conv with a hann windowed dft basis; `normalized="frame_length"` means dividing by sqrt(n_fft), not by the window energy.

## Outputs
- `output/web/`: the site
- `output/beat_this_final0.onnx` (83 MB), `output/beat_this_small0.onnx` (10.6 MB), `output/logmel.onnx` (4.5 MB), from the spike

## Check
2026-12-09, Kendrick (141 s) in chromium on the nvidia gpu from a clean profile: model downloaded and the beat playing at 12.5 s, the stored grid identical to the desktop's (188 beats, 47 downbeats, 80.98 bpm, start 8.02 s), decode 0.2 s, analysis about 1.5 s per 30 s part, replaying from the game's beat menu 0.5 s, no console errors. Under deno's webgpu the wasm gives the desktop's grid to 0.0 ms. The analysis wasm is 16.5 MB before compression (15.5 MB before the decoders moved in).

Earlier, SPIN THE BLOCK (231 s): with f32 weights the logits match pytorch within 5e-5 on wgpu and flex; with f16 the worst beat is one 20 ms frame off. The cpu fallback under deno: 375 s for that song without simd, 149 s with it, same grid.

Onnx spike on SPIN THE BLOCK: both checkpoints identical to pytorch; onnxruntime cpu took 7.6 s for final0 and 5.1 s for small0. small0 agrees with final0 on tempo but only 76% of its downbeats land within 70 ms of final0's.
