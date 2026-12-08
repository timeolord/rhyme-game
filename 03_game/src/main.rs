// freestyle over your own beat: each bar shows the word your line should land on
// run from the workspace root: cargo run --release --manifest-path 03_game/Cargo.toml -- <beat name>
use kira::sound::PlaybackState;
use kira::sound::static_sound::{StaticSoundData, StaticSoundHandle};
use kira::{AudioManager, AudioManagerSettings, DefaultBackend, Tween};
use macroquad::prelude::*;
use serde::Deserialize;

const BEATS_PER_BAR: usize = 4;
const BARS_PER_GROUP: usize = 4;
const TAP_TIMEOUT: f64 = 2.0;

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

// a few bars in a row share a rhyme group, then it switches
fn word_for_bar(groups: &[Vec<String>], seed: u64, bar: usize) -> &str {
    let group = &groups[(mix(seed ^ (bar / BARS_PER_GROUP) as u64) % groups.len() as u64) as usize];
    let pool = group.len().min(12);
    let offset = mix(seed.wrapping_add(bar as u64 / BARS_PER_GROUP as u64)) as usize;
    &group[(offset + bar % BARS_PER_GROUP) % pool]
}

fn load<T: for<'de> Deserialize<'de>>(path: &str) -> T {
    serde_json::from_str(&std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"))).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn centered(text: &str, y: f32, size: f32, color: Color) {
    let dims = measure_text(text, None, size as u16, 1.0);
    draw_text(text, (screen_width() - dims.width) / 2.0, y, size, color);
}

fn draw_frame(g: &Grid, groups: &[Vec<String>], seed: u64, pos: f64, status: &str) {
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

    match bar {
        Some(b) if b >= first => {
            let n = b - first;
            centered(word_for_bar(groups, seed, n), h * 0.5, 96.0, WHITE);
            centered(word_for_bar(groups, seed, n + 1), h * 0.65, 40.0, GRAY);
            if n > 0 { centered(word_for_bar(groups, seed, n - 1), h * 0.36, 32.0, DARKGRAY) }
        }
        Some(b) => centered(&format!("intro, words in {} bars", first - b), h * 0.5, 48.0, GRAY),
        None => centered("...", h * 0.5, 48.0, GRAY),
    }

    centered(&format!("{:.1} bpm   {}", g.bpm, status), h - 50.0, 22.0, GRAY);
    centered("space pause   t tap (first tap on the 1)   left/right shift the 1   up/down move start   n new words   r reset", h - 20.0, 18.0, DARKGRAY);
}

#[macroquad::main("rhyme game")]
async fn main() {
    let name = std::env::args().nth(1).expect("usage: rhyme_game <beat name>, see 01_analyze/output/");
    let analysis: Analysis = load(&format!("01_analyze/output/{name}/analysis.json"));
    let groups: Vec<Vec<String>> = load("02_corpus/output/rhymes.json");

    let mut manager = AudioManager::<DefaultBackend>::new(AudioManagerSettings::default()).expect("audio device");
    let sound = StaticSoundData::from_file(format!("01_analyze/output/{name}/audio.wav")).expect("audio.wav");
    let mut handle: StaticSoundHandle = manager.play(sound).expect("play");

    let auto = grid_from_analysis(&analysis);
    let mut grid = auto.clone();
    let mut taps: Vec<f64> = Vec::new();
    let mut seed: u64 = mix(get_time().to_bits());
    let mut status = String::from("auto grid");

    loop {
        let pos = handle.position();
        if is_key_pressed(KeyCode::Escape) { break }
        if is_key_pressed(KeyCode::Space) {
            match handle.state() {
                PlaybackState::Playing => handle.pause(Tween::default()),
                _ => handle.resume(Tween::default()),
            }
        }
        if is_key_pressed(KeyCode::T) {
            if taps.last().is_some_and(|&l| pos - l > TAP_TIMEOUT) { taps.clear() }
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
        if is_key_pressed(KeyCode::R) {
            grid = auto.clone();
            taps.clear();
            status = String::from("auto grid");
        }
        draw_frame(&grid, &groups, seed, pos, &status);
        next_frame().await
    }
}
