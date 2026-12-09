// freestyle over your own beat: bars scroll past, each with rhyme words on the beats its scheme marks
// run from the workspace root: cargo run --release --manifest-path 03_game/Cargo.toml -- <beat name>
mod grid;
mod scheme;
mod ui;

use grid::*;
use kira::sound::PlaybackState;
use kira::sound::static_sound::{StaticSoundData, StaticSoundHandle};
use kira::{AudioManager, AudioManagerSettings, DefaultBackend, Tween};
use macroquad::prelude::*;
use scheme::*;
use serde::Deserialize;
use ui::*;

const TAP_TIMEOUT: f64 = 2.0;
const SCHEMES_FILE: &str = "_shared/schemes.txt";

fn load<T: for<'de> Deserialize<'de>>(path: &str) -> T {
    serde_json::from_str(&std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"))).unwrap_or_else(|e| panic!("{path}: {e}"))
}

// bars from where the words start to the end of the song
fn word_bars(g: &Grid) -> usize {
    g.downbeats.len().saturating_sub(start_bar(g))
}

fn plan_for<'a>(groups: &'a [Group], seed: u64, scheme: &Scheme, g: &Grid) -> Plan<'a> {
    plan_words(groups, seed, scheme, word_bars(g))
}

// writes the scheme into the schemes file, replacing one with the same name
fn save_scheme(s: &Scheme) -> std::io::Result<()> {
    let text = std::fs::read_to_string(SCHEMES_FILE).unwrap_or_default();
    std::fs::write(SCHEMES_FILE, upsert_line(&text, s))
}

#[macroquad::main("rhyme game")]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    let name = args.get(1).expect("usage: rhyme_game <beat name> [--snap <out dir> <seconds>...], see 01_analyze/output/");
    let analysis: Analysis = load(&format!("01_analyze/output/{name}/analysis.json"));
    let groups: Vec<Group> = load("02_corpus/output/rhymes.json");
    let mut schemes = parse_schemes(&std::fs::read_to_string(SCHEMES_FILE).expect(SCHEMES_FILE));
    assert!(!schemes.is_empty(), "{SCHEMES_FILE} has no valid schemes");
    warm_fonts();

    // snapshot mode: draw the frame at each given song time to a png, no audio, fixed words, then exit;
    // after those it also draws the open dropdown, the editor, and a frame with internal rhymes
    if args.get(2).is_some_and(|a| a == "--snap") {
        let out = args.get(3).expect("--snap needs an output dir");
        let grid = grid_from_analysis(&analysis);
        let times: Vec<f64> = args[4..].iter().map(|t| t.parse::<f64>().expect("snapshot times are seconds")).collect();
        let first = times.first().copied().unwrap_or(0.0);
        let (division, bars) = parse_pattern("A..A..B..A../..C..B..C.../D.D.D.....A./AB.CD.......").unwrap();
        let inner = Scheme { name: String::from("triplets"), division, bars };
        let away = vec2(-1.0, -1.0);
        for t in &times {
            draw_frame(&grid, &plan_for(&groups, 1, &schemes[0], &grid), &schemes[0], *t, "snapshot");
            draw_seek_bar(&seek_bar(), &grid, *t, analysis.duration, false);
            draw_button_bar(&schemes, 0, false, away);
            get_screen_data().export_png(&format!("{out}/{t:.2}.png"));
            next_frame().await;
        }
        let shots: [(&str, Box<dyn Fn()>); 3] = [
            ("menu", Box::new(|| {
                draw_frame(&grid, &plan_for(&groups, 1, &schemes[0], &grid), &schemes[0], first, "snapshot");
                draw_seek_bar(&seek_bar(), &grid, first, analysis.duration, false);
                draw_button_bar(&schemes, 0, true, dropdown_item(1).center());
            })),
            ("editor", Box::new(|| {
                let ed = Editor { bars: inner.bars.clone(), division: inner.division, name: String::from("triplets"), ..new_editor(&schemes, 0) };
                draw_editor(&ed, &schemes, vec2(-1.0, -1.0));
            })),
            ("inner", Box::new(|| {
                draw_frame(&grid, &plan_for(&groups, 1, &inner, &grid), &inner, first, "snapshot");
                draw_seek_bar(&seek_bar(), &grid, first, analysis.duration, false);
            })),
        ];
        for (shot, draw) in shots.iter() {
            draw();
            get_screen_data().export_png(&format!("{out}/{shot}.png"));
            next_frame().await;
        }
        return;
    }

    let mut manager = AudioManager::<DefaultBackend>::new(AudioManagerSettings::default()).expect("audio device");
    let sound = StaticSoundData::from_file(format!("01_analyze/output/{name}/audio.wav")).expect("audio.wav");
    // loop the whole beat so it keeps going while you freestyle
    let mut handle: StaticSoundHandle = manager.play(sound.loop_region(..)).expect("play");

    let auto = grid_from_analysis(&analysis);
    let mut grid = auto.clone();
    let mut taps: Vec<f64> = Vec::new();
    // each tap session starts from a snapshot, and earlier tapped regions are fenced off by their start times
    let mut tap_base = grid.clone();
    let mut anchors: Vec<f64> = Vec::new();
    let mut anchors_base: Vec<f64> = Vec::new();
    let mut seed: u64 = mix(get_time().to_bits());
    // every word of the song, worked out up front so none repeats, and what it was worked out from
    let mut plan = plan_for(&groups, seed, &schemes[0], &grid);
    let mut plan_key: Option<(u64, Scheme, usize)> = None;
    let mut status = String::from("auto grid");
    let mut scheme: usize = 0;
    let mut menu_open = false;
    // the scheme editor, open while this is some
    let mut editor: Option<Editor> = None;
    // while dragging, the knob position is a preview and the actual seek happens on release
    let mut drag: Option<f64> = None;
    // the smoothed song time the screen follows, and the wall clock of the last frame
    let mut song_time = handle.position();
    let mut last_frame = get_time();

    loop {
        let bar = seek_bar();
        let mouse = mouse_position();
        let now = get_time();
        song_time = smooth_clock(song_time, handle.position(), now - last_frame, handle.state() == PlaybackState::Playing);
        last_frame = now;

        // while the editor is open it takes every click and key, the beat keeps playing underneath
        if let Some(ed) = editor.take() {
            let typed: Vec<char> = std::iter::from_fn(get_char_pressed).collect();
            let ed = editor_type(&ed, &typed, is_key_pressed(KeyCode::Backspace));
            let left = is_mouse_button_pressed(MouseButton::Left);
            let right = is_mouse_button_pressed(MouseButton::Right);
            let (ed, action) = if left || right { editor_click(&ed, &schemes, mouse.into(), right) } else { (ed, EditorAction::Nothing) };
            let action = if is_key_pressed(KeyCode::Escape) { EditorAction::Close } else { action };
            match action {
                EditorAction::Nothing => editor = Some(ed),
                EditorAction::Close => {}
                EditorAction::Play => {
                    (schemes, scheme) = upsert(&schemes, Scheme { name: String::from("unsaved"), division: ed.division, bars: ed.bars.clone() });
                    status = String::from("playing unsaved scheme");
                }
                EditorAction::Save if ed.name.trim().is_empty() => editor = Some(Editor { note: String::from("type a name first"), ..ed }),
                EditorAction::Save => {
                    let s = Scheme { name: ed.name.trim().to_string(), division: ed.division, bars: ed.bars.clone() };
                    match save_scheme(&s) {
                        Ok(()) => {
                            status = format!("saved {} to {SCHEMES_FILE}", s.name);
                            (schemes, scheme) = upsert(&schemes, s);
                        }
                        Err(e) => editor = Some(Editor { note: format!("could not save: {e}"), ..ed }),
                    }
                }
            }
            match &editor {
                Some(ed) => draw_editor(ed, &schemes, mouse.into()),
                None => draw_frame(&grid, &plan, &schemes[scheme], song_time, &status),
            }
            next_frame().await;
            continue;
        }

        if is_key_pressed(KeyCode::E) || is_mouse_button_pressed(MouseButton::Left) && edit_button().contains(mouse.into()) {
            // drop the e that opened it so it doesn't land in the name
            std::iter::from_fn(get_char_pressed).for_each(drop);
            editor = Some(new_editor(&schemes, scheme));
            menu_open = false;
            next_frame().await;
            continue;
        }
        // the dropdown gets clicks first, so a click on the open list never reaches the seek bar
        let menu_click = is_mouse_button_pressed(MouseButton::Left) && (menu_open || dropdown_button().contains(mouse.into()));
        if menu_click {
            (menu_open, scheme) = dropdown_click(menu_open, scheme, schemes.len(), mouse.into());
        }
        if !menu_click && is_mouse_button_pressed(MouseButton::Left) && on_seek_bar(&bar, mouse) || drag.is_some() && is_mouse_button_down(MouseButton::Left) {
            drag = Some(seek_time(&bar, mouse.0, analysis.duration));
        }
        if let Some(t) = drag.filter(|_| is_mouse_button_released(MouseButton::Left)) {
            handle.seek_to(t);
            taps.clear();
            drag = None;
        }
        let pos = drag.unwrap_or(song_time);
        if is_key_pressed(KeyCode::Escape) { break }
        if is_key_pressed(KeyCode::Space) {
            match handle.state() {
                PlaybackState::Playing => handle.pause(Tween::default()),
                _ => handle.resume(Tween::default()),
            }
        }
        if is_key_pressed(KeyCode::T) {
            if taps.last().is_some_and(|&l| (pos - l).abs() > TAP_TIMEOUT) { taps.clear() }
            if taps.is_empty() {
                tap_base = grid.clone();
                anchors_base = anchors.clone();
            }
            taps.push(pos);
            if taps.len() >= 4 {
                let until = anchors_base.iter().copied().filter(|&a| a > taps[0] + 0.1).fold(analysis.duration, f64::min);
                grid = apply_taps(&tap_base, &taps, until);
                anchors = [anchors_base.clone(), vec![fit_taps(&taps).0]].concat();
                status = format!("tapped {}-{} ({} taps)", clock(taps[0]), clock(until), taps.len());
            } else {
                status = format!("tapping {}/4", taps.len());
            }
        }
        if is_key_pressed(KeyCode::Right) { grid = shift_phase(&grid, 1) }
        if is_key_pressed(KeyCode::Left) { grid = shift_phase(&grid, -1) }
        if is_key_pressed(KeyCode::LeftBracket) { grid = half_time(&grid) }
        if is_key_pressed(KeyCode::RightBracket) { grid = double_time(&grid) }
        if is_key_pressed(KeyCode::Up) { grid = shift_start(&grid, 1) }
        if is_key_pressed(KeyCode::Down) { grid = shift_start(&grid, -1) }
        if is_key_pressed(KeyCode::N) { seed = mix(seed) }
        if is_key_pressed(KeyCode::S) { scheme = (scheme + 1) % schemes.len() }
        if is_key_pressed(KeyCode::R) {
            handle.seek_to(0.0);
            handle.resume(Tween::default());
            taps.clear();
        }
        if is_key_pressed(KeyCode::G) {
            grid = auto.clone();
            taps.clear();
            anchors.clear();
            status = String::from("auto grid");
        }
        // replan only when something the plan depends on changed: new words, another scheme, or a moved start
        let key = (seed, schemes[scheme].clone(), word_bars(&grid));
        if plan_key.as_ref() != Some(&key) {
            plan = plan_for(&groups, seed, &schemes[scheme], &grid);
            plan_key = Some(key);
        }
        draw_frame(&grid, &plan, &schemes[scheme], pos, &status);
        draw_seek_bar(&bar, &grid, pos, analysis.duration, drag.is_some());
        draw_button_bar(&schemes, scheme, menu_open, mouse.into());
        next_frame().await
    }
}
