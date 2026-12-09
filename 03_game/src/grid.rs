// the beat grid: beat and downbeat times, the edits a person makes to them, and a smoothed song clock
use serde::Deserialize;

pub const BEATS_PER_BAR: usize = 4;

#[derive(Deserialize)]
pub struct Analysis {
    pub start: f64,
    pub duration: f64,
    pub beats: Vec<f64>,
    pub downbeats: Vec<f64>,
}

// a beat grid is the beat times, the time of every "1", and when the words begin
// bars come straight from the downbeat list, so a tempo change or an odd length bar can't push later bars out of place
#[derive(Clone)]
pub struct Grid {
    pub beats: Vec<f64>,
    pub downbeats: Vec<f64>,
    pub start: f64,
}

// what looks wrong about a fresh grid, so the player knows to fix it with taps: the tempo out of the 60 to 200 bpm
// range rap lives in, or too few beats or bars to play over
pub fn grid_problems(a: &Analysis) -> Vec<String> {
    let bpm = match (a.beats.first(), a.beats.last()) {
        (Some(f), Some(l)) if a.beats.len() > 1 && l > f => 60.0 * (a.beats.len() - 1) as f64 / (l - f),
        _ => 0.0,
    };
    [
        ((60.0..=200.0).contains(&bpm), format!("{bpm:.0} bpm is out of range")),
        (a.beats.len() >= 16, String::from("fewer than 16 beats")),
        (a.downbeats.len() >= 4, String::from("fewer than 4 bars")),
    ]
    .into_iter()
    .filter(|(ok, _)| !ok)
    .map(|(_, p)| p)
    .collect()
}

pub fn grid_from_analysis(a: &Analysis) -> Grid {
    Grid { beats: a.beats.clone(), downbeats: a.downbeats.clone(), start: a.start }
}

// index of the last time at or before t, none before the first
pub fn index_at(times: &[f64], t: f64) -> Option<usize> {
    times.partition_point(|&x| x <= t).checked_sub(1)
}

pub fn nearest_index(times: &[f64], t: f64) -> usize {
    let i = times.partition_point(|&x| x < t);
    [i.saturating_sub(1), i.min(times.len().saturating_sub(1))].into_iter().min_by(|&a, &b| (times[a] - t).abs().total_cmp(&(times[b] - t).abs())).unwrap_or(0)
}

pub fn merged(a: Vec<f64>, b: Vec<f64>) -> Vec<f64> {
    let mut all = [a, b].concat();
    all.sort_by(f64::total_cmp);
    all
}

// points halfway between neighbours, plus one half a gap past the end so the last bar doubles too
pub fn midpoints(times: &[f64]) -> Vec<f64> {
    let tail = times.windows(2).last().map(|w| w[1] + (w[1] - w[0]) / 2.0);
    times.windows(2).map(|w| (w[0] + w[1]) / 2.0).chain(tail).collect()
}

// tempo where you are right now, the average gap over the nearby beats
pub fn local_bpm(g: &Grid, t: f64) -> f64 {
    let i = index_at(&g.beats, t).unwrap_or(0);
    let (lo, hi) = (i.saturating_sub(4), (i + 4).min(g.beats.len().saturating_sub(1)));
    if hi > lo { 60.0 * (hi - lo) as f64 / (g.beats[hi] - g.beats[lo]) } else { 0.0 }
}

// first bar whose 1 is at or after the start time
pub fn start_bar(g: &Grid) -> usize {
    g.downbeats.partition_point(|&d| d < g.start - 0.05)
}

pub fn shift_start(g: &Grid, bars: i64) -> Grid {
    let target = (start_bar(g) as i64 + bars).clamp(0, g.downbeats.len() as i64 - 1) as usize;
    Grid { start: g.downbeats.get(target).copied().unwrap_or(g.start), ..g.clone() }
}

// moves every 1 by k beats
pub fn shift_phase(g: &Grid, k: i64) -> Grid {
    let moved = |d: f64| usize::try_from(nearest_index(&g.beats, d) as i64 + k).ok().and_then(|i| g.beats.get(i).copied());
    Grid { downbeats: g.downbeats.iter().filter_map(|&d| moved(d)).collect(), ..g.clone() }
}

// twice the beats, every old bar becomes two bars
pub fn double_time(g: &Grid) -> Grid {
    Grid { beats: merged(g.beats.clone(), midpoints(&g.beats)), downbeats: merged(g.downbeats.clone(), midpoints(&g.downbeats)), ..g.clone() }
}

// half the beats, keeping the ones the 1s sit on, every two bars become one
pub fn half_time(g: &Grid) -> Grid {
    let parity = g.downbeats.first().map_or(0, |&d| nearest_index(&g.beats, d) % 2);
    Grid {
        beats: g.beats.iter().enumerate().filter(|(i, _)| i % 2 == parity).map(|(_, &b)| b).collect(),
        downbeats: g.downbeats.iter().step_by(2).copied().collect(),
        ..g.clone()
    }
}

// least squares line through the taps: slope is the period, intercept is where the first tap (the "1") lands
pub fn fit_taps(taps: &[f64]) -> (f64, f64) {
    let n = taps.len() as f64;
    let mean_i = (n - 1.0) / 2.0;
    let mean_t = taps.iter().sum::<f64>() / n;
    let cov = taps.iter().enumerate().map(|(i, t)| (i as f64 - mean_i) * (t - mean_t)).sum::<f64>();
    let var = (0..taps.len()).map(|i| (i as f64 - mean_i).powi(2)).sum::<f64>();
    let period = cov / var;
    (mean_t - period * mean_i, period)
}

// the tapped tempo replaces the grid from the first tap up to `until`, everything outside that stays as it was
pub fn apply_taps(g: &Grid, taps: &[f64], until: f64) -> Grid {
    let (t0, period) = fit_taps(taps);
    let fresh: Vec<f64> = (0..).map(|k| t0 + k as f64 * period).take_while(|&t| t < until - period / 2.0).collect();
    let outside = |v: &[f64]| v.iter().copied().filter(|&t| t < t0 - period / 2.0 || t >= until - period / 2.0).collect::<Vec<_>>();
    Grid {
        beats: merged(outside(&g.beats), fresh.clone()),
        downbeats: merged(outside(&g.downbeats), fresh.iter().step_by(BEATS_PER_BAR).copied().collect()),
        start: g.start,
    }
}

// kira only moves its position once per audio buffer (about 10ms), so drawing straight from it judders;
// instead run on the wall clock and nudge toward the audio position, snapping on seeks, loops and pauses
pub fn smooth_clock(prev: f64, audio: f64, dt: f64, playing: bool) -> f64 {
    let predicted = prev + dt;
    match (playing, audio - predicted) {
        (true, err) if err.abs() < 0.05 => predicted + err * 0.1,
        _ => audio,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn even_grid(n: usize) -> Grid {
        let beats: Vec<f64> = (0..n).map(|i| i as f64 * 0.5).collect();
        Grid { downbeats: beats.iter().step_by(4).copied().collect(), beats, start: 0.0 }
    }

    #[test]
    fn grid_problems_flag_odd_grids() {
        let a = |n: usize, step: f64| Analysis { start: 0.0, duration: 60.0, beats: (0..n).map(|i| i as f64 * step).collect(), downbeats: (0..n).step_by(4).map(|i| i as f64 * step).collect() };
        assert!(grid_problems(&a(64, 0.5)).is_empty());
        assert_eq!(grid_problems(&a(64, 0.2)), vec![String::from("300 bpm is out of range")]);
        assert_eq!(grid_problems(&a(8, 0.5)).len(), 2);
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
