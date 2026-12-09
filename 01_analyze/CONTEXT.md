# 01_analyze - beat file to beat grid

One job: the beat tracker both builds share. `beat_model/` is a rust crate that turns a beat file's bytes into samples to play and a grid (beats, downbeats, bpm, start). The desktop game links it and runs it on a thread, the browser runs the same crate as wasm in a web worker. Nothing here runs on its own during play; the game calls it.

## Inputs
- Working (this run): a beat file's bytes, from `../beats/` on the desktop or from the visitor's library in the browser
- Reference (every run): `output/beat_this_final0.safetensors`, the Beat This weights at half precision, made once by `export_weights.py`

Do NOT load: `../02_corpus/`, `../03_game/` internals, `../04_web/site/`.

## Process
1. Weights, once (needs pytorch, which the dev shell has): `python 01_analyze/export_weights.py final0 <any beat file> [f32]` from the root. It writes `output/beat_this_final0.safetensors` (40.8 MB, batch norms folded, mel filterbank included), or `_f32` for checking the port without rounding, plus `output/fixture.safetensors` (one spectrogram chunk and pytorch's logits for it). `../play.fish` runs it when the weights are missing.
2. The crate, in the order a beat goes through it:
   - `src/decode.rs`: symphonia decodes the file (mp3, aac/m4a, flac, ogg vorbis, opus through symphonia-opus, wav, aiff, caf, mkv/webm), the channels are averaged and rubato resamples to 22050 hz, what the model was trained on. Neither build uses its platform's own decoder, so both hear and analyze exactly the same samples.
   - `src/lib.rs`: Beat This rebuilt on burn, on wgpu (webgpu in the browser) with burn's flex cpu backend as the fallback.
   - `src/analysis.rs`: log mel with realfft, the chunked model run, peak picking, then the cleanup below.
   - `src/tracker.rs`: what both builds call. `start(weights, allow_gpu)` picks the device and loads the model, `Tracker::analyze(decoded)` makes the grid, `file_id(bytes)` is the sha 256 a beat is known by in either library, and `version` (`ANALYSIS_VERSION` plus a hash of the weights) tags stored grids so they redo themselves when either changes. Bump `ANALYSIS_VERSION` whenever a change moves grids.
   - `src/web.rs`: the wasm-bindgen face of the tracker for the browser's worker.
3. The cleanup after the model:
   - one grid for the whole song: the tracker often follows every other beat in half time sections, doubles up, or slides a 16th off for a few bars (the kendrick beat does all three). So a grid is walked out one period at a time from an anchor, forward and backward, snapping to a detection only when one lands within 0.15 of a period of where the next beat should be and otherwise placing the beat where it should be. The period is the slope over the last 32 beats, so gradual tempo changes still get through. Every 4th detection is tried as the anchor and the grid that agrees with the most detections wins. A beat switch that jumps phase is not followed.
   - downbeats: detected 1s further than 0.15 of a period from a grid beat are ignored, the rest are snapped to a beat and their position mod 4 is smoothed, a shift only counts once it repeats 3 times, then a 1 is placed every 4 beats. A lasting shift leaves one short bar where it happens.
   - bpm is the slope of beat time against beat index, and `start` is the first downbeat whose bar is at least 0.6 of the median bar loudness, which skips quiet intros.
4. Builds: native checks and tests use the `native` profile (release without lto, rebuilds in seconds); the release profile with fat lto is for the wasm download, built by `../04_web/build_wasm.fish`.

## Outputs
- `output/beat_this_final0.safetensors` (and `_f32`, `fixture.safetensors`)
- `output/<beat name>/analysis.json`: written by the desktop game the first time it opens a beat, the grid plus the file's `id`, the `version` and the `source` file name. The browser keeps the same thing in indexeddb.

## Check
From `01_analyze/beat_model`:
- `cargo test --profile native --lib`: chunking, peak merging, and the grid cleanup on octave flips and a stretch slid a 16th off.
- `cargo run --profile native --bin check -- ../output/beat_this_final0_f32.safetensors ../output/fixture.safetensors <wgpu|flex>`: one chunk's logits against pytorch.
- `cargo run --profile native --bin file -- ../output/beat_this_final0.safetensors <beat file> [analysis.json] [wgpu|flex]`: the whole shared path on one file, compared with a stored grid.
- `deno run --allow-read 04_web/check_wasm.js 01_analyze/output/beat_this_final0.safetensors <beat file> <analysis.json>` from the root: the built wasm through the worker's calls, compared with the grid the desktop stored. Both builds should agree to 0.0 ms.

The real check is a person playing it in `03_game` and watching the orange dot land on the 1. A grid that looks wrong (bpm outside 60 to 200, under 16 beats or 4 bars) is flagged in the game's status line.

## Results
2026-12-09, all 5 beats in `beats/`: the rust path (symphonia, rubato, f16 weights) against the old python pipeline (ffmpeg, soxr, f32 pytorch) gave the same beat and downbeat counts and bpm everywhere, starts within 20 ms, mean beat offsets under 2.3 ms and a handful of beats a frame off. Kendrick: desktop and browser grids identical (188 beats, 47 downbeats, 80.98 bpm, start 8.02 s).
