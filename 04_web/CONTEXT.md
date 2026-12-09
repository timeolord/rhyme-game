# 04_web - the game in the browser

One job: run the whole thing at www.melkyway.ca/rhyme-game, a static page in the GitHub Pages site at `~/website`, with beat analysis done in the visitor's browser so uploads never leave their machine.

## Plan
1. Spike, done: export Beat This to onnx and check it against pytorch. Result below.
2. Analysis in the browser: decode and resample the upload to 22050 hz mono with the Web Audio API, run `logmel.onnx` and the beat model with ONNX Runtime Web (WebGPU when available, wasm otherwise), chunk and aggregate like `split_predict_aggregate`, peak pick like the minimal postprocessor, then the same octave fix, downbeat smoothing and start detection as `../01_analyze/analyze.py`.
3. Game to wasm: build `../03_game` for `wasm32-unknown-unknown` with macroquad's web loader. Audio playback, the file picker and the model go through a small js layer, since kira does not work with macroquad's loader. The rhyme corpus and schemes are fetched as static files; saved schemes live in browser storage.
4. Publish: copy the build into `~/website` under `rhyme-game/` and link it from the projects page.

## Inputs
- Working (this run): a decoded beat, `../01_analyze/output/<name>/audio.wav` for checking
- Reference (every run): `../02_corpus/output/rhymes.json`, `../_shared/schemes.txt`, `../_shared/game_rules.md`

Do NOT load: `../beats/`, the python analysis internals beyond what step 2 mirrors.

## Process
1. Run `python 04_web/export_onnx.py <final0|small0> <wav>` from the root. It writes `output/beat_this_<checkpoint>.onnx` and `output/logmel.onnx`, then checks spectrogram, logits and final beats against pytorch on the wav.
2. torch cannot export torchaudio's complex stft, so `LogMelPlain` rebuilds the log mel from a strided conv with a hann windowed dft basis; `normalized="frame_length"` means dividing by sqrt(n_fft), not by the window energy.

## Outputs
- `output/beat_this_final0.onnx` (83 MB), `output/beat_this_small0.onnx` (10.6 MB), `output/logmel.onnx` (4.5 MB, almost all of it the dft basis)

## Check
The export script prints `identical: True` when onnxruntime gives the same beats and downbeats as pytorch. Spike on SPIN THE BLOCK (231 s): both checkpoints identical to pytorch; onnxruntime cpu took 7.6 s for final0 and 5.1 s for small0. small0 agrees with final0 on tempo (125 bpm, beats a frame apart) but only 76% of its downbeats land within 70 ms of final0's.
