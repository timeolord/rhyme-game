# 03_game - play a beat with rhyme prompts

One job: play a beat and scroll through its bars, with rhyme words on the beats the scheme marks, synced to the grid.

## Inputs
- Working (this run): `../01_analyze/output/<name>/audio.wav`, `../01_analyze/output/<name>/analysis.json`
- Reference (every run): `../02_corpus/output/rhymes.json`, `../_shared/schemes.txt`, `../_shared/game_rules.md`

Do NOT load: `../beats/`, the python scripts.

## Process
1. If either check upstream is missing or `fail`, stop and say which.
2. Run `cargo run --release --manifest-path 03_game/Cargo.toml -- <name>` from the root.
3. Code: `src/grid.rs` beat grid and clock, `src/scheme.rs` schemes and word picking, `src/ui.rs` drawing and the editor, `src/platform.rs` what differs between the desktop and browser builds (audio, data files, saving schemes), `src/main.rs` the loop. The browser build is made by `../04_web/build_site.fish`.
4. Controls are buttons, no hotkeys (keys clash with browser shortcuts, firefox searches the page as you type). Along the bottom: play/pause, restart, tap (click in time, first click on the 1, 4 clicks minimum, a 2 second gap starts over; the tapped tempo applies from the first tap until the next place you tapped, or the end, so a song with a tempo change is fixed by tapping each section), `< 1` and `1 >` shift which beat is the 1, `< start` and `start >` move where the words start by a bar, half and double change the beat level, new words, auto grid (drops taps and nudges). Hovering a button explains it in the status line. Top right: the scheme dropdown and the edit button for the scheme editor, which saves into `../_shared/schemes.txt` (in the browser, into browser storage). Click or drag the seek bar to jump around; the orange tick on it is where the words start. The beat loops when it ends. The only typing is a scheme's name in the editor.

## Outputs
- none on disk, it's the game

## Check (visual)
To look at the screen without opening a window, run `_tools/snap.fish <name> <out dir> <seconds>...`: it renders the frame at each song time to a png on a headless x server with no audio and fixed words.

## Check
A person plays it: the orange dot lands on the 1 and the words change on the bar. If not, fix it with taps and arrows, and note beats that needed fixing so 01 can improve.
