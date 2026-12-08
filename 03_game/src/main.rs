// freestyle over your own beat: a 4 bar block on screen, each bar ending on the word your line should land on
// run from the workspace root: cargo run --release --manifest-path 03_game/Cargo.toml -- <beat name>
use kira::sound::PlaybackState;
use kira::sound::static_sound::{StaticSoundData, StaticSoundHandle};
use kira::{AudioManager, AudioManagerSettings, DefaultBackend, Tween};
use macroquad::prelude::*;
use serde::Deserialize;

const BEATS_PER_BAR: usize = 4;
const TAP_TIMEOUT: f64 = 2.0;

// a rhyme scheme from _shared/schemes.txt: one letter per bar, same letter rhymes, x is a free bar with no word
struct Scheme {
    pattern: String,
    name: String,
}

// one scheme per line, pattern then an optional name; blank lines, comments and malformed patterns are skipped
fn parse_schemes(text: &str) -> Vec<Scheme> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| l.split_once(char::is_whitespace).unwrap_or((l, "")))
        .filter(|(p, _)| p.bytes().all(|b| b.is_ascii_uppercase()))
        .map(|(p, n)| Scheme { pattern: p.to_string(), name: n.trim().to_string() })
        .collect()
}

#[derive(Deserialize)]
struct Analysis {
    start: f64,
    duration: f64,
    beats: Vec<f64>,
    downbeats: Vec<f64>,
}

// a beat grid is the beat times, the time of every "1", and when the words begin
// bars come straight from the downbeat list, so a tempo change or an odd length bar can't push later bars out of place
#[derive(Clone)]
struct Grid {
    beats: Vec<f64>,
    downbeats: Vec<f64>,
    start: f64,
}

fn grid_from_analysis(a: &Analysis) -> Grid {
    Grid { beats: a.beats.clone(), downbeats: a.downbeats.clone(), start: a.start }
}

// index of the last time at or before t, none before the first
fn index_at(times: &[f64], t: f64) -> Option<usize> {
    times.partition_point(|&x| x <= t).checked_sub(1)
}

fn nearest_index(times: &[f64], t: f64) -> usize {
    let i = times.partition_point(|&x| x < t);
    [i.saturating_sub(1), i.min(times.len().saturating_sub(1))].into_iter().min_by(|&a, &b| (times[a] - t).abs().total_cmp(&(times[b] - t).abs())).unwrap_or(0)
}

fn merged(a: Vec<f64>, b: Vec<f64>) -> Vec<f64> {
    let mut all = [a, b].concat();
    all.sort_by(f64::total_cmp);
    all
}

// points halfway between neighbours, plus one half a gap past the end so the last bar doubles too
fn midpoints(times: &[f64]) -> Vec<f64> {
    let tail = times.windows(2).last().map(|w| w[1] + (w[1] - w[0]) / 2.0);
    times.windows(2).map(|w| (w[0] + w[1]) / 2.0).chain(tail).collect()
}

// tempo where you are right now, the average gap over the nearby beats
fn local_bpm(g: &Grid, t: f64) -> f64 {
    let i = index_at(&g.beats, t).unwrap_or(0);
    let (lo, hi) = (i.saturating_sub(4), (i + 4).min(g.beats.len().saturating_sub(1)));
    if hi > lo { 60.0 * (hi - lo) as f64 / (g.beats[hi] - g.beats[lo]) } else { 0.0 }
}

// first bar whose 1 is at or after the start time
fn start_bar(g: &Grid) -> usize {
    g.downbeats.partition_point(|&d| d < g.start - 0.05)
}

fn shift_start(g: &Grid, bars: i64) -> Grid {
    let target = (start_bar(g) as i64 + bars).clamp(0, g.downbeats.len() as i64 - 1) as usize;
    Grid { start: g.downbeats.get(target).copied().unwrap_or(g.start), ..g.clone() }
}

// moves every 1 by k beats
fn shift_phase(g: &Grid, k: i64) -> Grid {
    let moved = |d: f64| usize::try_from(nearest_index(&g.beats, d) as i64 + k).ok().and_then(|i| g.beats.get(i).copied());
    Grid { downbeats: g.downbeats.iter().filter_map(|&d| moved(d)).collect(), ..g.clone() }
}

// twice the beats, every old bar becomes two bars
fn double_time(g: &Grid) -> Grid {
    Grid { beats: merged(g.beats.clone(), midpoints(&g.beats)), downbeats: merged(g.downbeats.clone(), midpoints(&g.downbeats)), ..g.clone() }
}

// half the beats, keeping the ones the 1s sit on, every two bars become one
fn half_time(g: &Grid) -> Grid {
    let parity = g.downbeats.first().map_or(0, |&d| nearest_index(&g.beats, d) % 2);
    Grid {
        beats: g.beats.iter().enumerate().filter(|(i, _)| i % 2 == parity).map(|(_, &b)| b).collect(),
        downbeats: g.downbeats.iter().step_by(2).copied().collect(),
        ..g.clone()
    }
}

// least squares line through the taps: slope is the period, intercept is where the first tap (the "1") lands
fn fit_taps(taps: &[f64]) -> (f64, f64) {
    let n = taps.len() as f64;
    let mean_i = (n - 1.0) / 2.0;
    let mean_t = taps.iter().sum::<f64>() / n;
    let cov = taps.iter().enumerate().map(|(i, t)| (i as f64 - mean_i) * (t - mean_t)).sum::<f64>();
    let var = (0..taps.len()).map(|i| (i as f64 - mean_i).powi(2)).sum::<f64>();
    let period = cov / var;
    (mean_t - period * mean_i, period)
}

// the tapped tempo replaces the grid from the first tap up to `until`, everything outside that stays as it was
fn apply_taps(g: &Grid, taps: &[f64], until: f64) -> Grid {
    let (t0, period) = fit_taps(taps);
    let fresh: Vec<f64> = (0..).map(|k| t0 + k as f64 * period).take_while(|&t| t < until - period / 2.0).collect();
    let outside = |v: &[f64]| v.iter().copied().filter(|&t| t < t0 - period / 2.0 || t >= until - period / 2.0).collect::<Vec<_>>();
    Grid {
        beats: merged(outside(&g.beats), fresh.clone()),
        downbeats: merged(outside(&g.downbeats), fresh.iter().step_by(BEATS_PER_BAR).copied().collect()),
        start: g.start,
    }
}

fn mix(x: u64) -> u64 {
    let x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    let x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
    x ^ (x >> 31)
}

fn letter_for_bar(scheme: &str, bar: usize) -> u8 {
    scheme.as_bytes()[bar % scheme.len()]
}

// a set of rhyming words and the phonemes they share, from the last stressed vowel on
#[derive(Deserialize)]
struct Group {
    key: String,
    words: Vec<String>,
}

fn vowel(g: &Group) -> &str {
    g.key.split(' ').next().unwrap_or("")
}

// each block picks a group per letter in order, walking from a random spot past any group whose stressed vowel
// an earlier letter already took, so a and b never rhyme or slant rhyme by accident
fn group_for(groups: &[Group], seed: u64, block: usize, letter: u8) -> &Group {
    let n = groups.len();
    let start = (mix(seed ^ block as u64) % n as u64) as usize;
    let step = 1 + (mix(seed ^ block as u64 ^ 0x9e3779b97f4a7c15) % (n as u64 - 1)) as usize;
    let picks = (0..=(letter - b'A') as usize).fold(Vec::<usize>::new(), |picked, l| {
        let first = (start + l * step) % n;
        let free = |i: &usize| picked.iter().all(|&p| vowel(&groups[p]) != vowel(&groups[*i]));
        let pick = (0..n).map(|j| (first + j) % n).find(free).unwrap_or(first);
        [picked, vec![pick]].concat()
    });
    &groups[picks[picks.len() - 1]]
}

// none for a free bar, otherwise the next unused word of that letter's group within the block
fn word_for_bar<'a>(groups: &'a [Group], seed: u64, scheme: &str, bar: usize) -> Option<&'a str> {
    let (block, pos) = (bar / scheme.len(), bar % scheme.len());
    let letter = letter_for_bar(scheme, bar);
    (letter != b'X').then(|| {
        let words = &group_for(groups, seed, block, letter).words;
        let nth = scheme.as_bytes()[..pos].iter().filter(|&&l| l == letter).count();
        let offset = mix(seed.wrapping_add(block as u64)) as usize;
        words[(offset + nth) % words.len().min(12)].as_str()
    })
}

fn letter_color(letter: u8) -> Color {
    match letter {
        b'A' => ORANGE,
        b'B' => SKYBLUE,
        b'C' => LIME,
        b'D' => PINK,
        b'E' => YELLOW,
        b'F' => VIOLET,
        _ => GRAY,
    }
}

fn dim(c: Color, by: f32) -> Color {
    Color { a: by, ..c }
}

fn load<T: for<'de> Deserialize<'de>>(path: &str) -> T {
    serde_json::from_str(&std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"))).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn centered(text: &str, y: f32, size: f32, color: Color) {
    let dims = measure_text(text, None, size as u16, 1.0);
    draw_text(text, (screen_width() - dims.width) / 2.0, y, size, color);
}

// how long rows take to glide up one slot when a new bar starts
const SCROLL_SECONDS: f64 = 0.25;
// upcoming bars shown below the playing one
const ROWS_AHEAD: usize = 3;

// brightness by slot: 0 is the playing bar, negative already played, positive coming up, fading out past the last slot
fn slot_alpha(s: f32) -> f32 {
    match s {
        s if s < -1.0 => 0.25 * (s + 2.0).max(0.0),
        s if s < 0.0 => 1.0 + 0.75 * s,
        s if s < 1.0 => 1.0 - 0.5 * s,
        s if s <= ROWS_AHEAD as f32 => 0.5,
        s => 0.5 * (ROWS_AHEAD as f32 + 1.0 - s).max(0.0),
    }
}

// one beat dot: the playing beat is big, beats already played in this bar stay filled, the 1 is orange
fn draw_dot(x: f32, y: f32, k: usize, now: bool, in_bar: Option<usize>, alpha: f32) {
    let playing = now && in_bar == Some(k);
    let played = now && in_bar.is_some_and(|i| i > k);
    let base = if k == 0 { ORANGE } else { WHITE };
    let color = match (playing, played) {
        (true, _) => base,
        (_, true) => dim(base, 0.5),
        _ => dim(DARKGRAY, alpha),
    };
    draw_circle(x, y, if playing { 16.0 } else { 10.0 }, color);
}

// a row is one bar: scheme letter, beats 1 to 3 as dots, the rhyme word on beat 4; intro bars are just four dots
fn draw_row(groups: &[Group], seed: u64, scheme: &str, word_bar: Option<usize>, y: f32, alpha: f32, now: bool, in_bar: Option<usize>) {
    let col = |k: usize| screen_width() / 2.0 - 230.0 + k as f32 * 80.0;
    (0..BEATS_PER_BAR - 1).for_each(|k| draw_dot(col(k), y, k, now, in_bar, alpha));
    let last = BEATS_PER_BAR - 1;
    match word_bar.map(|b| (letter_for_bar(scheme, b), word_for_bar(groups, seed, scheme, b))) {
        Some((letter, word)) => {
            draw_text(&(letter as char).to_string(), col(0) - 70.0, y + 11.0, 32.0, dim(letter_color(letter), alpha));
            match word {
                Some(word) => {
                    let landing = now && in_bar == Some(last);
                    let color = if landing { WHITE } else { dim(letter_color(letter), alpha) };
                    draw_text(word, col(last) - 12.0, y + 16.0, if landing { 60.0 } else { 48.0 }, color);
                }
                None => draw_dot(col(last), y, last, now, in_bar, alpha),
            }
        }
        None => draw_dot(col(last), y, last, now, in_bar, alpha),
    }
}

fn draw_frame(g: &Grid, groups: &[Group], seed: u64, scheme: &str, pos: f64, status: &str) {
    clear_background(Color::from_rgba(18, 18, 24, 255));
    let h = screen_height();
    let bar = index_at(&g.downbeats, pos);
    // beats since the 1, long bars just keep the last dot lit
    let in_bar = bar.and_then(|b| index_at(&g.beats, pos).map(|i| i.saturating_sub(nearest_index(&g.beats, g.downbeats[b])).min(BEATS_PER_BAR - 1)));
    let first = start_bar(g);
    let n = bar.unwrap_or(0);

    // eased glide right after each 1: rows start one slot low and settle into place
    let since = bar.map_or(SCROLL_SECONDS, |b| pos - g.downbeats[b]);
    let p = (since / SCROLL_SECONDS).clamp(0.0, 1.0) as f32;
    let lag = (1.0 - p).powi(3);
    let (y_now, spacing) = (h * 0.3, h * 0.12);

    (n.saturating_sub(2)..=n + ROWS_AHEAD + 1).filter(|&k| k < g.downbeats.len().max(1)).for_each(|k| {
        let slot = k as f32 - n as f32 + lag;
        let alpha = slot_alpha(slot);
        if alpha > 0.0 {
            let word_bar = (k >= first).then(|| k - first);
            draw_row(groups, seed, scheme, word_bar, (y_now + slot * spacing).round(), alpha, bar == Some(k), in_bar);
        }
    });

    if n < first || bar.is_none() {
        let left = first - n;
        centered(&format!("intro, words in {} bar{}", left, if left == 1 { "" } else { "s" }), y_now + (ROWS_AHEAD as f32 + 1.0) * spacing, 28.0, GRAY);
    }

    centered(&format!("{:.1} bpm   {}   {}", local_bpm(g, pos), scheme, status), h - 50.0, 22.0, GRAY);
    centered("space pause  t tap  left/right the 1  up/down start  [ ] half/double  s scheme  n words  r restart  g auto grid", h - 20.0, 16.0, DARKGRAY);
}

// kira only moves its position once per audio buffer (about 10ms), so drawing straight from it judders;
// instead run on the wall clock and nudge toward the audio position, snapping on seeks, loops and pauses
fn smooth_clock(prev: f64, audio: f64, dt: f64, playing: bool) -> f64 {
    let predicted = prev + dt;
    match (playing, audio - predicted) {
        (true, err) if err.abs() < 0.05 => predicted + err * 0.1,
        _ => audio,
    }
}

// the scheme dropdown in the top right: a button showing the current scheme, and a list under it while open
fn dropdown_button() -> Rect {
    Rect::new(screen_width() - 250.0, 14.0, 236.0, 32.0)
}

fn dropdown_item(i: usize) -> Rect {
    let b = dropdown_button();
    Rect::new(b.x, b.y + b.h * (i + 1) as f32, b.w, b.h)
}

// a click toggles the list on the button, picks a scheme on an item, and closes the list anywhere else
fn dropdown_click(open: bool, selected: usize, count: usize, mouse: Vec2) -> (bool, usize) {
    match (dropdown_button().contains(mouse), open) {
        (true, _) => (!open, selected),
        (false, true) => (false, (0..count).find(|&i| dropdown_item(i).contains(mouse)).unwrap_or(selected)),
        (false, false) => (false, selected),
    }
}

fn draw_scheme_label(s: &Scheme, r: Rect) {
    s.pattern.bytes().enumerate().for_each(|(i, l)| { draw_text(&(l as char).to_string(), r.x + 12.0 + i as f32 * 14.0, r.y + 22.0, 22.0, letter_color(l)); });
    draw_text(&s.name, r.x + 24.0 + s.pattern.len() as f32 * 14.0, r.y + 21.0, 20.0, GRAY);
}

fn draw_dropdown(schemes: &[Scheme], selected: usize, open: bool, mouse: Vec2) {
    let (bg, hover, edge) = (Color::from_rgba(30, 30, 40, 255), Color::from_rgba(48, 48, 62, 255), Color::from_rgba(70, 70, 86, 255));
    let b = dropdown_button();
    draw_rectangle(b.x, b.y, b.w, b.h, if b.contains(mouse) || open { hover } else { bg });
    draw_rectangle_lines(b.x, b.y, b.w, b.h, 1.0, edge);
    draw_scheme_label(&schemes[selected], b);
    draw_text(if open { "^" } else { "v" }, b.x + b.w - 20.0, b.y + 21.0, 20.0, GRAY);
    if open {
        schemes.iter().enumerate().for_each(|(i, s)| {
            let r = dropdown_item(i);
            draw_rectangle(r.x, r.y, r.w, r.h, if r.contains(mouse) { hover } else { bg });
            if i == selected { draw_rectangle(r.x, r.y, 3.0, r.h, ORANGE) }
            draw_scheme_label(s, r);
        });
        let last = dropdown_item(schemes.len() - 1);
        draw_rectangle_lines(b.x, b.y, b.w, last.y + last.h - b.y, 1.0, edge);
    }
}

// the seek bar spans the window minus room for the time labels on each side
struct SeekBar {
    x: f32,
    y: f32,
    w: f32,
}

fn seek_bar() -> SeekBar {
    SeekBar { x: 80.0, y: screen_height() - 90.0, w: screen_width() - 160.0 }
}

fn on_seek_bar(b: &SeekBar, (mx, my): (f32, f32)) -> bool {
    mx >= b.x - 10.0 && mx <= b.x + b.w + 10.0 && (my - b.y).abs() < 16.0
}

fn seek_time(b: &SeekBar, mx: f32, duration: f64) -> f64 {
    ((mx - b.x) / b.w).clamp(0.0, 1.0) as f64 * duration
}

fn clock(t: f64) -> String {
    format!("{}:{:02}", t as u64 / 60, t as u64 % 60)
}

fn draw_seek_bar(b: &SeekBar, g: &Grid, pos: f64, duration: f64, dragging: bool) {
    let at = |t: f64| b.x + (t / duration).clamp(0.0, 1.0) as f32 * b.w;
    draw_rectangle(b.x, b.y - 3.0, b.w, 6.0, Color::from_rgba(60, 60, 70, 255));
    draw_rectangle(b.x, b.y - 3.0, at(pos) - b.x, 6.0, GRAY);
    // orange tick where the words start
    draw_rectangle(at(g.start) - 1.0, b.y - 9.0, 2.0, 18.0, ORANGE);
    draw_circle(at(pos), b.y, if dragging { 10.0 } else { 7.0 }, WHITE);
    draw_text(&clock(pos), 20.0, b.y + 6.0, 20.0, GRAY);
    draw_text(&clock(duration), b.x + b.w + 16.0, b.y + 6.0, 20.0, GRAY);
}

#[macroquad::main("rhyme game")]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    let name = args.get(1).expect("usage: rhyme_game <beat name> [--snap <out dir> <seconds>...], see 01_analyze/output/");
    let analysis: Analysis = load(&format!("01_analyze/output/{name}/analysis.json"));
    let groups: Vec<Group> = load("02_corpus/output/rhymes.json");
    let schemes = parse_schemes(&std::fs::read_to_string("_shared/schemes.txt").expect("_shared/schemes.txt"));
    assert!(!schemes.is_empty(), "_shared/schemes.txt has no valid schemes");

    // snapshot mode: draw the frame at each given song time to a png, no audio, fixed words, then exit
    if args.get(2).is_some_and(|a| a == "--snap") {
        let out = args.get(3).expect("--snap needs an output dir");
        let grid = grid_from_analysis(&analysis);
        for t in args[4..].iter().map(|t| t.parse::<f64>().expect("snapshot times are seconds")) {
            draw_frame(&grid, &groups, 1, &schemes[0].pattern, t, "snapshot");
            draw_seek_bar(&seek_bar(), &grid, t, analysis.duration, false);
            draw_dropdown(&schemes, 0, false, vec2(-1.0, -1.0));
            get_screen_data().export_png(&format!("{out}/{t:.2}.png"));
            next_frame().await;
        }
        // one more frame with the scheme list open, hovering the second entry
        let t = args.get(4).and_then(|t| t.parse::<f64>().ok()).unwrap_or(0.0);
        draw_frame(&grid, &groups, 1, &schemes[0].pattern, t, "snapshot");
        draw_seek_bar(&seek_bar(), &grid, t, analysis.duration, false);
        draw_dropdown(&schemes, 0, true, dropdown_item(1).center());
        get_screen_data().export_png(&format!("{out}/menu.png"));
        next_frame().await;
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
    let mut status = String::from("auto grid");
    let mut scheme: usize = 0;
    let mut menu_open = false;
    // while dragging, the knob position is a preview and the actual seek happens on release
    let mut drag: Option<f64> = None;
    // the smoothed song time the screen follows, and the wall clock of the last frame
    let mut song_time = handle.position();
    let mut last_frame = get_time();

    loop {
        let bar = seek_bar();
        let mouse = mouse_position();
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
        let now = get_time();
        song_time = smooth_clock(song_time, handle.position(), now - last_frame, handle.state() == PlaybackState::Playing);
        last_frame = now;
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
        draw_frame(&grid, &groups, seed, &schemes[scheme].pattern, pos, &status);
        draw_seek_bar(&bar, &grid, pos, analysis.duration, drag.is_some());
        draw_dropdown(&schemes, scheme, menu_open, mouse.into());
        next_frame().await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // 50 groups over only 5 vowels, so accidental vowel clashes would be common without the rule
    const VOWELS: [&str; 6] = ["AA", "EY", "IY", "OW", "UW", "AY"];

    fn fake_groups() -> Vec<Group> {
        (0..50).map(|g| Group { key: format!("{} T", VOWELS[g % VOWELS.len()]), words: (0..6).map(|w| format!("{g}_{w}")).collect() }).collect()
    }

    fn group_of(word: &str) -> &str {
        word.split('_').next().unwrap()
    }

    fn vowel_of(word: &str) -> usize {
        group_of(word).parse::<usize>().unwrap() % VOWELS.len()
    }

    // same letter shares a group with distinct words, different letters never share a group or a stressed vowel
    fn follows(scheme: &str, seed: u64, block: usize) -> bool {
        let groups = fake_groups();
        let len = scheme.len();
        let words: Vec<Option<&str>> = (block * len..block * len + len).map(|b| word_for_bar(&groups, seed, scheme, b)).collect();
        let pairs = (0..len).flat_map(|i| (i + 1..len).map(move |j| (i, j)));
        pairs.into_iter().all(|(i, j)| match (scheme.as_bytes()[i], scheme.as_bytes()[j], words[i], words[j]) {
            (b'X', _, None, _) | (_, b'X', _, None) => true,
            (a, b, Some(x), Some(y)) if a == b => group_of(x) == group_of(y) && x != y,
            (_, _, Some(x), Some(y)) => group_of(x) != group_of(y) && vowel_of(x) != vowel_of(y),
            _ => false,
        })
    }

    #[test]
    fn every_scheme_holds_across_seeds_and_blocks() {
        let schemes = parse_schemes(include_str!("../../_shared/schemes.txt"));
        assert!(!schemes.is_empty());
        assert!(schemes.iter().all(|s| (0..200u64).all(|seed| (0..20).all(|block| follows(&s.pattern, mix(seed), block)))));
        // longer patterns with more letters hold too
        assert!(["AABBCCDD", "ABCABC"].iter().all(|s| (0..200u64).all(|seed| (0..20).all(|block| follows(s, mix(seed), block)))));
    }

    #[test]
    fn schemes_file_parsing() {
        let s = parse_schemes("# comment\n\nAABB couplets\nabab lowercase is skipped\nXAXA\nAB-AB not a pattern\n");
        let got: Vec<(&str, &str)> = s.iter().map(|s| (s.pattern.as_str(), s.name.as_str())).collect();
        assert_eq!(got, vec![("AABB", "couplets"), ("XAXA", "")]);
    }

    #[test]
    fn free_bars_have_no_word() {
        let groups = fake_groups();
        assert!(word_for_bar(&groups, 1, "XAXA", 0).is_none() && word_for_bar(&groups, 1, "XAXA", 1).is_some());
    }

    fn even_grid(n: usize) -> Grid {
        let beats: Vec<f64> = (0..n).map(|i| i as f64 * 0.5).collect();
        Grid { downbeats: beats.iter().step_by(4).copied().collect(), beats, start: 0.0 }
    }

    #[test]
    fn half_then_double_round_trips() {
        let g = even_grid(64);
        let back = double_time(&half_time(&g));
        assert_eq!(half_time(&g).beats.len(), 32);
        assert_eq!(half_time(&g).downbeats.len(), 8);
        assert_eq!(back.downbeats, g.downbeats);
    }

    #[test]
    fn taps_only_change_their_region() {
        let g = even_grid(64);
        // tap a slower tempo from 10s, fenced at 20s
        let tapped = apply_taps(&g, &[10.0, 10.6, 11.2, 11.8], 20.0);
        let before = |v: &[f64]| v.iter().copied().filter(|&t| t < 9.9).collect::<Vec<_>>();
        let after = |v: &[f64]| v.iter().copied().filter(|&t| t >= 20.0).collect::<Vec<_>>();
        assert_eq!(before(&tapped.beats), before(&g.beats));
        assert_eq!(after(&tapped.beats), after(&g.beats));
        assert!(tapped.beats.iter().any(|&t| (t - 10.6).abs() < 1e-9));
        assert!(tapped.downbeats.iter().any(|&t| (t - 12.4).abs() < 1e-9));
    }

    #[test]
    fn shifting_the_one_moves_every_bar() {
        let g = even_grid(32);
        assert_eq!(shift_phase(&g, 1).downbeats, vec![0.5, 2.5, 4.5, 6.5, 8.5, 10.5, 12.5, 14.5]);
    }

    #[test]
    fn smooth_clock_turns_steps_into_even_motion() {
        // audio position in 10.7ms steps, frames every 16.7ms
        let audio = |t: f64| (t / 0.0107).floor() * 0.0107;
        let frames: Vec<f64> = (0..300).map(|i| i as f64 / 60.0).collect();
        let clocks: Vec<f64> = frames.windows(2).scan(0.0, |c, w| { *c = smooth_clock(*c, audio(w[1]), w[1] - w[0], true); Some(*c) }).collect();
        let steps: Vec<f64> = clocks.windows(2).map(|w| w[1] - w[0]).skip(60).collect();
        let raw: Vec<f64> = frames.windows(2).map(|w| audio(w[1]) - audio(w[0])).skip(60).collect();
        let spread = |v: &[f64]| v.iter().cloned().fold(f64::MIN, f64::max) - v.iter().cloned().fold(f64::MAX, f64::min);
        assert!(spread(&steps) < 0.002, "smoothed steps vary by {}", spread(&steps));
        assert!(spread(&raw) > 0.01);
        assert!(clocks.iter().zip(&frames[1..]).skip(60).all(|(c, t)| (c - t).abs() < 0.012));
    }

    #[test]
    fn smooth_clock_snaps_on_seek_and_pause() {
        assert_eq!(smooth_clock(10.0, 42.0, 0.016, true), 42.0);
        assert_eq!(smooth_clock(10.0, 10.0, 0.016, false), 10.0);
    }
}
