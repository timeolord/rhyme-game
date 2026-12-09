# 03_game - play a beat with rhyme prompts

One job: pick a beat, play it and scroll through its bars, with rhyme words on the beats the scheme marks, synced to the grid. The same code is the desktop game and the browser game; `src/platform.rs` holds the little that differs.

## Inputs
- Working (this run): beat files in `../beats/` (desktop) or the browser's library, and their stored grids in `../01_analyze/output/<name>/analysis.json` (desktop)
- Reference (every run): `../01_analyze/output/beat_this_final0.safetensors` (desktop), `../02_corpus/output/rhymes.json`, `../_shared/schemes.txt`, `../_shared/game_rules.md`

Do NOT load: the tracker's internals beyond `src/tracker.rs` and `src/decode.rs`, the python scripts.

## Process
1. If the weights or the corpus are missing, stop and say which (`../play.fish` makes both).
2. Run `cargo run --release --manifest-path 03_game/Cargo.toml -- [beat name] [--cpu]` from the root. It opens on the beat menu (or straight into the named beat): the library is `beats/`, newest first, with each beat's length once analyzed. Click a beat to open it: it is decoded, analyzed by the tracker on a thread the first time (or when the analysis version changed) with progress in the status line, and the grid is stored. `rescan beats/` picks up new files, a file dropped on the window is copied into `beats/` and opened, `x` moves a beat to `beats/removed/`. In the browser the same menu reads `add a beat` (the file chooser) and `x` deletes the stored copy. `--cpu` skips the gpu, like `?cpu` in the browser.
3. Code: `src/grid.rs` beat grid and clock, `src/scheme.rs` schemes and word picking, `src/ui.rs` drawing and the editor, `src/platform.rs` what differs between the desktop and browser builds (where the library and settings live, how the tracker is reached, what plays audio), `src/main.rs` the loop. The browser build is made by `../04_web/build_site.fish`.
4. Controls are buttons, no hotkeys (keys clash with browser shortcuts, firefox searches the page as you type). Along the bottom: play/pause, restart, tap (click in time, first click on the 1, 4 clicks minimum, a 2 second gap starts over; the tapped tempo applies from the first tap until the next place you tapped, or the end, so a song with a tempo change is fixed by tapping each section), `< 1` and `1 >` shift which beat is the 1, `< start` and `start >` move where the words start by a bar, half and double change the beat level, new words, slant and multi (toggles for how loose rhymes may be, see `game_rules.md`), auto grid (drops taps and nudges). The middle of the top edge is left free, the browser page puts its record buttons there. Hovering a button explains it in the status line. Top left: `beats` back to the beat menu, and the volume (what you hear, remembered). Top right: the edit button for the scheme editor, and the scheme dropdown, whose tick boxes and last item set up random. Your own schemes are saved apart from the templates and laid over them at startup, in `03_game/output/` on the desktop and browser storage in the browser, along with the last scheme picked, the ticked random schemes, the rhyme toggles and the volume. Click or drag the seek bar to jump around; the orange tick on it is where the words start. The beat loops when it ends. The only typing is a scheme's name in the editor.

## Outputs
- none on disk, it's the game

## Check (visual)
To look at the screen without opening a window, run `_tools/snap.fish <name> <out dir> <seconds>...`: it renders the frame at each song time to a png on a headless x server with no audio and fixed words.

## Check
A person plays it: the orange dot lands on the 1 and the words change on the bar. If not, fix it with taps and arrows, and note beats that needed fixing so 01 can improve.
