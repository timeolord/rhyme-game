// freestyle over your own beat: each bar shows the word your line should land on
// run from the workspace root: cargo run --release --manifest-path 03_game/Cargo.toml -- <beat name>
use kira::sound::PlaybackState;
use kira::sound::static_sound::{StaticSoundData, StaticSoundHandle};
use kira::{AudioManager, AudioManagerSettings, DefaultBackend, Tween};
use macroquad::prelude::*;
use serde::Deserialize;

const BEATS_PER_BAR: usize = 4;
const TAP_TIMEOUT: f64 = 2.0;

// one letter per bar in a 4 bar block, same letter means same rhyme group, x is a free bar with no target word
const SCHEMES: [&str; 5] = ["AABB", "ABAB", "AAAA", "ABBA", "XAXA"];

#[derive(Deserialize)]
struct Analysis {
    bpm: f64,
    start: f64,
    duration: f64,
    beats: Vec<f64>,
    downbeats: Vec<f64>,
}

// a beat grid is the beat times, which beat index is a "1", and when the words begin
#[derive(Clone)]
struct Grid {
    beats: Vec<f64>,
    bar_phase: usize,
    start: f64,
    bpm: f64,
}

fn nearest_index(beats: &[f64], t: f64) -> usize {
    (0..beats.len()).min_by(|&a, &b| (beats[a] - t).abs().total_cmp(&(beats[b] - t).abs())).unwrap_or(0)
}

fn grid_from_analysis(a: &Analysis) -> Grid {
    let bar_phase = a.downbeats.first().map_or(0, |&d| nearest_index(&a.beats, d) % BEATS_PER_BAR);
    Grid { beats: a.beats.clone(), bar_phase, start: a.start, bpm: a.bpm }
}

// least squares line through the taps: slope is the period, intercept is where the first tap (the "1") lands
fn grid_from_taps(taps: &[f64], duration: f64, start: f64) -> Grid {
    let n = taps.len() as f64;
    let mean_i = (n - 1.0) / 2.0;
    let mean_t = taps.iter().sum::<f64>() / n;
    let cov = taps.iter().enumerate().map(|(i, t)| (i as f64 - mean_i) * (t - mean_t)).sum::<f64>();
    let var = (0..taps.len()).map(|i| (i as f64 - mean_i).powi(2)).sum::<f64>();
    let period = cov / var;
    let t0 = mean_t - period * mean_i;
    let before = (t0 / period).floor() as usize;
    let beats = (0..).map(|k| t0 + (k as f64 - before as f64) * period).take_while(|&t| t < duration).collect();
    Grid { beats, bar_phase: before % BEATS_PER_BAR, start, bpm: 60.0 / period }
}

// beat index at time t, none before the first beat
fn beat_at(g: &Grid, t: f64) -> Option<usize> {
    g.beats.partition_point(|&b| b <= t).checked_sub(1)
}

// index of the first full bar at or after the start time
fn start_bar(g: &Grid) -> usize {
    let i = beat_at(g, g.start + 0.05).unwrap_or(0);
    (i.saturating_sub(g.bar_phase) + BEATS_PER_BAR - 1) / BEATS_PER_BAR
}

fn shift_start(g: &Grid, bars: i64) -> Grid {
    let period = 60.0 / g.bpm;
    Grid { start: (g.start + bars as f64 * BEATS_PER_BAR as f64 * period).max(0.0), ..g.clone() }
}

fn mix(x: u64) -> u64 {
    let x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    let x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
    x ^ (x >> 31)
}

fn letter_for_bar(scheme: &str, bar: usize) -> u8 {
    scheme.as_bytes()[bar % scheme.len()]
}

// each block of bars picks distinct groups per letter: a random start plus a nonzero step keeps a and b apart
fn group_for(groups: &[Vec<String>], seed: u64, block: usize, letter: u8) -> &[String] {
    let n = groups.len() as u64;
    let start = mix(seed ^ block as u64) % n;
    let step = 1 + mix(seed ^ block as u64 ^ 0x9e3779b97f4a7c15) % (n - 1);
    &groups[((start + (letter - b'A') as u64 * step) % n) as usize]
}

// none for a free bar, otherwise the next unused word of that letter's group within the block
fn word_for_bar<'a>(groups: &'a [Vec<String>], seed: u64, scheme: &str, bar: usize) -> Option<&'a str> {
    let (block, pos) = (bar / scheme.len(), bar % scheme.len());
    let letter = letter_for_bar(scheme, bar);
    (letter != b'X').then(|| {
        let group = group_for(groups, seed, block, letter);
        let nth = scheme.as_bytes()[..pos].iter().filter(|&&l| l == letter).count();
        let offset = mix(seed.wrapping_add(block as u64)) as usize;
        group[(offset + nth) % group.len().min(12)].as_str()
    })
}

fn letter_color(letter: u8) -> Color {
    match letter {
        b'A' => ORANGE,
        b'B' => SKYBLUE,
        b'C' => LIME,
        b'D' => PINK,
        _ => GRAY,
    }
}

fn dim(c: Color, by: f32) -> Color {
    Color { a: by, ..c }
}

fn prompt(groups: &[Vec<String>], seed: u64, scheme: &str, bar: usize) -> String {
    word_for_bar(groups, seed, scheme, bar).map_or(String::from("free bar"), String::from)
}

fn load<T: for<'de> Deserialize<'de>>(path: &str) -> T {
    serde_json::from_str(&std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"))).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn centered(text: &str, y: f32, size: f32, color: Color) {
    let dims = measure_text(text, None, size as u16, 1.0);
    draw_text(text, (screen_width() - dims.width) / 2.0, y, size, color);
}

fn draw_frame(g: &Grid, groups: &[Vec<String>], seed: u64, scheme: &str, pos: f64, status: &str) {
    clear_background(Color::from_rgba(18, 18, 24, 255));
    let (w, h) = (screen_width(), screen_height());
    let beat = beat_at(g, pos).filter(|&i| i >= g.bar_phase);
    let bar = beat.map(|i| (i - g.bar_phase) / BEATS_PER_BAR);
    let in_bar = beat.map(|i| (i - g.bar_phase) % BEATS_PER_BAR);
    let first = start_bar(g);

    // four beat dots, the current one lit, the "1" a different color
    (0..BEATS_PER_BAR).for_each(|k| {
        let lit = in_bar == Some(k);
        let color = match (lit, k) { (true, 0) => ORANGE, (true, _) => WHITE, _ => DARKGRAY };
        draw_circle(w / 2.0 + (k as f32 - 1.5) * 60.0, h * 0.2, if lit { 18.0 } else { 12.0 }, color);
    });

    // the scheme strip, colored by letter, with the current bar's slot highlighted
    let slot = bar.filter(|&b| b >= first).map(|b| (b - first) % scheme.len());
    scheme.bytes().enumerate().for_each(|(k, l)| {
        let x = w / 2.0 + (k as f32 - 1.5) * 60.0 - 10.0;
        let color = if slot == Some(k) { letter_color(l) } else { dim(letter_color(l), 0.35) };
        draw_text(&(l as char).to_string(), x, h * 0.28, if slot == Some(k) { 40.0 } else { 30.0 }, color);
    });

    match bar {
        Some(b) if b >= first => {
            let n = b - first;
            let color_of = |bar: usize| letter_color(letter_for_bar(scheme, bar));
            centered(&prompt(groups, seed, scheme, n), h * 0.52, 96.0, color_of(n));
            centered(&prompt(groups, seed, scheme, n + 1), h * 0.67, 40.0, dim(color_of(n + 1), 0.6));
            if n > 0 { centered(&prompt(groups, seed, scheme, n - 1), h * 0.39, 32.0, dim(color_of(n - 1), 0.3)) }
        }
        Some(b) => centered(&format!("intro, words in {} bars", first - b), h * 0.52, 48.0, GRAY),
        None => centered("...", h * 0.52, 48.0, GRAY),
    }

    centered(&format!("{:.1} bpm   {}   {}", g.bpm, scheme, status), h - 50.0, 22.0, GRAY);
    centered("space pause   t tap   left/right shift the 1   up/down move start   s scheme   n new words   r reset", h - 20.0, 18.0, DARKGRAY);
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
    let name = std::env::args().nth(1).expect("usage: rhyme_game <beat name>, see 01_analyze/output/");
    let analysis: Analysis = load(&format!("01_analyze/output/{name}/analysis.json"));
    let groups: Vec<Vec<String>> = load("02_corpus/output/rhymes.json");

    let mut manager = AudioManager::<DefaultBackend>::new(AudioManagerSettings::default()).expect("audio device");
    let sound = StaticSoundData::from_file(format!("01_analyze/output/{name}/audio.wav")).expect("audio.wav");
    // loop the whole beat so it keeps going while you freestyle
    let mut handle: StaticSoundHandle = manager.play(sound.loop_region(..)).expect("play");

    let auto = grid_from_analysis(&analysis);
    let mut grid = auto.clone();
    let mut taps: Vec<f64> = Vec::new();
    let mut seed: u64 = mix(get_time().to_bits());
    let mut status = String::from("auto grid");
    let mut scheme: usize = 0;
    // while dragging, the knob position is a preview and the actual seek happens on release
    let mut drag: Option<f64> = None;

    loop {
        let bar = seek_bar();
        let mouse = mouse_position();
        if is_mouse_button_pressed(MouseButton::Left) && on_seek_bar(&bar, mouse) || drag.is_some() && is_mouse_button_down(MouseButton::Left) {
            drag = Some(seek_time(&bar, mouse.0, analysis.duration));
        }
        if let Some(t) = drag.filter(|_| is_mouse_button_released(MouseButton::Left)) {
            handle.seek_to(t);
            taps.clear();
            drag = None;
        }
        let pos = drag.unwrap_or_else(|| handle.position());
        if is_key_pressed(KeyCode::Escape) { break }
        if is_key_pressed(KeyCode::Space) {
            match handle.state() {
                PlaybackState::Playing => handle.pause(Tween::default()),
                _ => handle.resume(Tween::default()),
            }
        }
        if is_key_pressed(KeyCode::T) {
            if taps.last().is_some_and(|&l| (pos - l).abs() > TAP_TIMEOUT) { taps.clear() }
            taps.push(pos);
            if taps.len() >= 4 {
                grid = grid_from_taps(&taps, analysis.duration, grid.start);
                status = format!("tapped grid ({} taps)", taps.len());
            } else {
                status = format!("tapping {}/4", taps.len());
            }
        }
        if is_key_pressed(KeyCode::Right) { grid.bar_phase = (grid.bar_phase + 1) % BEATS_PER_BAR }
        if is_key_pressed(KeyCode::Left) { grid.bar_phase = (grid.bar_phase + BEATS_PER_BAR - 1) % BEATS_PER_BAR }
        if is_key_pressed(KeyCode::Up) { grid = shift_start(&grid, 1) }
        if is_key_pressed(KeyCode::Down) { grid = shift_start(&grid, -1) }
        if is_key_pressed(KeyCode::N) { seed = mix(seed) }
        if is_key_pressed(KeyCode::S) { scheme = (scheme + 1) % SCHEMES.len() }
        if is_key_pressed(KeyCode::R) {
            grid = auto.clone();
            taps.clear();
            status = String::from("auto grid");
        }
        draw_frame(&grid, &groups, seed, SCHEMES[scheme], pos, &status);
        draw_seek_bar(&bar, &grid, pos, analysis.duration, drag.is_some());
        next_frame().await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_groups() -> Vec<Vec<String>> {
        (0..50).map(|g| (0..6).map(|w| format!("{g}_{w}")).collect()).collect()
    }

    fn group_of(word: &str) -> &str {
        word.split('_').next().unwrap()
    }

    // same letter shares a group with distinct words, different letters never share a group
    fn follows(scheme: &str, seed: u64, block: usize) -> bool {
        let groups = fake_groups();
        let bars: Vec<usize> = (block * 4..block * 4 + 4).collect();
        let words: Vec<Option<&str>> = bars.iter().map(|&b| word_for_bar(&groups, seed, scheme, b)).collect();
        let pairs = (0..4).flat_map(|i| (i + 1..4).map(move |j| (i, j)));
        pairs.into_iter().all(|(i, j)| match (scheme.as_bytes()[i], scheme.as_bytes()[j], words[i], words[j]) {
            (b'X', _, None, _) | (_, b'X', _, None) => true,
            (a, b, Some(x), Some(y)) if a == b => group_of(x) == group_of(y) && x != y,
            (_, _, Some(x), Some(y)) => group_of(x) != group_of(y),
            _ => false,
        })
    }

    #[test]
    fn every_scheme_holds_across_seeds_and_blocks() {
        assert!(SCHEMES.iter().all(|s| (0..200u64).all(|seed| (0..20).all(|block| follows(s, mix(seed), block)))));
    }

    #[test]
    fn free_bars_have_no_word() {
        let groups = fake_groups();
        assert!(word_for_bar(&groups, 1, "XAXA", 0).is_none() && word_for_bar(&groups, 1, "XAXA", 1).is_some());
    }
}
