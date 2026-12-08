// freestyle over your own beat: a 4 bar block on screen, each bar ending on the word your line should land on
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

// how a row is drawn depends on whether its bar already happened, is playing, or is coming up
#[derive(Clone, Copy, PartialEq)]
enum RowState {
    Past,
    Now,
    Next,
}

fn row_alpha(s: RowState) -> f32 {
    match s {
        RowState::Past => 0.25,
        RowState::Now => 1.0,
        RowState::Next => 0.5,
    }
}

// one beat dot: the playing beat is big, beats already played in this bar stay filled, the 1 is orange
fn draw_dot(x: f32, y: f32, k: usize, state: RowState, in_bar: Option<usize>) {
    let playing = state == RowState::Now && in_bar == Some(k);
    let played = state == RowState::Now && in_bar.is_some_and(|i| i > k);
    let base = if k == 0 { ORANGE } else { WHITE };
    let color = match (playing, played, state) {
        (true, _, _) => base,
        (_, true, _) => dim(base, 0.5),
        (_, _, RowState::Past) => Color::from_rgba(40, 40, 48, 255),
        _ => DARKGRAY,
    };
    draw_circle(x, y, if playing { 16.0 } else { 10.0 }, color);
}

// a row is one bar: the scheme letter, beats 1 to 3 as dots, and the rhyme word sitting on beat 4
fn draw_row(groups: &[Vec<String>], seed: u64, scheme: &str, bar: usize, y: f32, state: RowState, in_bar: Option<usize>) {
    let col = |k: usize| screen_width() / 2.0 - 230.0 + k as f32 * 80.0;
    let letter = letter_for_bar(scheme, bar);
    let alpha = row_alpha(state);
    draw_text(&(letter as char).to_string(), col(0) - 70.0, y + 11.0, 32.0, dim(letter_color(letter), alpha));
    (0..BEATS_PER_BAR - 1).for_each(|k| draw_dot(col(k), y, k, state, in_bar));
    match word_for_bar(groups, seed, scheme, bar) {
        Some(word) => {
            let landing = state == RowState::Now && in_bar == Some(BEATS_PER_BAR - 1);
            let color = if landing { WHITE } else { dim(letter_color(letter), alpha) };
            draw_text(word, col(BEATS_PER_BAR - 1) - 12.0, y + 16.0, if landing { 60.0 } else { 48.0 }, color);
        }
        None => draw_dot(col(BEATS_PER_BAR - 1), y, BEATS_PER_BAR - 1, state, in_bar),
    }
}

fn draw_frame(g: &Grid, groups: &[Vec<String>], seed: u64, scheme: &str, pos: f64, status: &str) {
    clear_background(Color::from_rgba(18, 18, 24, 255));
    let h = screen_height();
    let bar = index_at(&g.downbeats, pos);
    // beats since the 1, long bars just keep the last dot lit
    let in_bar = bar.and_then(|b| index_at(&g.beats, pos).map(|i| i.saturating_sub(nearest_index(&g.beats, g.downbeats[b])).min(BEATS_PER_BAR - 1)));
    let first = start_bar(g);
    let row_y = |r: usize| h * 0.18 + r as f32 * h * 0.13;

    match bar {
        // the whole 4 bar block of the scheme, one row per bar
        Some(b) if b >= first => {
            let n = b - first;
            let block = n - n % scheme.len();
            (0..scheme.len()).for_each(|r| {
                let state = match (block + r).cmp(&n) {
                    std::cmp::Ordering::Less => RowState::Past,
                    std::cmp::Ordering::Equal => RowState::Now,
                    std::cmp::Ordering::Greater => RowState::Next,
                };
                draw_row(groups, seed, scheme, block + r, row_y(r), state, in_bar);
            });
            // during the last bar of a block, peek at the first word of the next one
            if n % scheme.len() == scheme.len() - 1 {
                centered(&format!("next  {}", prompt(groups, seed, scheme, block + scheme.len())), row_y(4), 26.0, GRAY);
            }
        }
        Some(b) => {
            (0..BEATS_PER_BAR).for_each(|k| draw_dot(screen_width() / 2.0 - 120.0 + k as f32 * 80.0, row_y(1), k, RowState::Now, in_bar));
            centered(&format!("intro, words in {} bars", first - b), row_y(2), 40.0, GRAY);
        }
        None => centered("...", row_y(1), 48.0, GRAY),
    }

    centered(&format!("{:.1} bpm   {}   {}", local_bpm(g, pos), scheme, status), h - 50.0, 22.0, GRAY);
    centered("space pause  t tap  left/right the 1  up/down start  [ ] half/double  s scheme  n words  r reset", h - 20.0, 16.0, DARKGRAY);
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
    // each tap session starts from a snapshot, and earlier tapped regions are fenced off by their start times
    let mut tap_base = grid.clone();
    let mut anchors: Vec<f64> = Vec::new();
    let mut anchors_base: Vec<f64> = Vec::new();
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
        if is_key_pressed(KeyCode::S) { scheme = (scheme + 1) % SCHEMES.len() }
        if is_key_pressed(KeyCode::R) {
            grid = auto.clone();
            taps.clear();
            anchors.clear();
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
}
