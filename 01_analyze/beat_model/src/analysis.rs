// the whole beat analysis from 22050 hz mono audio to the grid the game reads, mirroring beat this's inference
// step for step (log mel spectrogram, chunked model run, peak picking), then the game's cleanup of the grid
use crate::BeatThis;
use burn::prelude::*;
use realfft::RealFftPlanner;
use serde::Serialize;

pub const SAMPLE_RATE: usize = 22050;
const N_FFT: usize = 1024;
const HOP: usize = 441;
const MELS: usize = 128;
const FPS: f64 = 50.0;
const CHUNK: usize = 1500;
const BORDER: usize = 6;

// the grid as both builds store it, the desktop adds the file's id, the analysis version and the source name
#[derive(Serialize, Debug, Clone)]
pub struct Analysis {
    pub bpm: f64,
    pub start: f64,
    pub duration: f64,
    pub beats: Vec<f64>,
    pub downbeats: Vec<f64>,
}

// torchaudio's MelSpectrogram as beat this configures it: centered reflect padded stft with a periodic hann window,
// magnitude over sqrt(n_fft), the given filterbank (513 x 128), then log1p(1000 x). returns frames x 128, row major
pub fn logmel(audio: &[f32], fb: &[f32]) -> Vec<f32> {
    let pad = N_FFT / 2;
    let n = audio.len();
    let reflect = |i: isize| -> f32 {
        let j = if i < 0 { -i } else if i >= n as isize { 2 * (n as isize - 1) - i } else { i };
        audio[j as usize]
    };
    let window: Vec<f32> = (0..N_FFT).map(|i| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / N_FFT as f32).cos()).collect();
    let fft = RealFftPlanner::<f32>::new().plan_fft_forward(N_FFT);
    let frames = n / HOP + 1;
    let bins = N_FFT / 2 + 1;
    let norm = (N_FFT as f32).sqrt();
    // mel filters are triangles, so each band only needs the bins where its weights are nonzero
    let bands: Vec<(usize, Vec<f32>)> = (0..MELS)
        .map(|m| {
            let nonzero: Vec<usize> = (0..bins).filter(|&b| fb[b * MELS + m] != 0.0).collect();
            match (nonzero.first(), nonzero.last()) {
                (Some(&lo), Some(&hi)) => (lo, (lo..=hi).map(|b| fb[b * MELS + m]).collect()),
                _ => (0, Vec::new()),
            }
        })
        .collect();
    (0..frames)
        .flat_map(|f| {
            let mut input: Vec<f32> = (0..N_FFT).map(|i| reflect((f * HOP + i) as isize - pad as isize) * window[i]).collect();
            let mut spectrum = fft.make_output_vec();
            fft.process(&mut input, &mut spectrum).expect("fft sizes match the plan");
            let mag: Vec<f32> = spectrum.iter().map(|c| c.norm() / norm).collect();
            bands.iter().map(move |(lo, w)| (1000.0 * w.iter().zip(&mag[*lo..]).map(|(a, b)| a * b).sum::<f32>()).ln_1p()).collect::<Vec<_>>()
        })
        .collect()
}

// chunk starts as beat this's split_piece computes them, each chunk overlapping the last by the border
fn chunk_starts(frames: usize) -> Vec<isize> {
    let step = CHUNK - 2 * BORDER;
    let mut starts: Vec<isize> = (0..).map(|i| -(BORDER as isize) + (i * step) as isize).take_while(|&s| s < frames as isize - BORDER as isize).collect();
    if frames > step {
        *starts.last_mut().expect("at least one chunk") = frames as isize - (CHUNK - BORDER) as isize;
    }
    starts
}

// runs the model over the whole spectrogram in chunks and stitches the logits back together; earlier chunks win
// where they overlap, like overlap_mode="keep_first"
// on_chunk hears (chunks done, chunks total) after each chunk, for a progress bar
pub async fn frame_logits(model: &BeatThis, spect: &[f32], device: &Device, on_chunk: &dyn Fn(usize, usize)) -> Result<(Vec<f32>, Vec<f32>), String> {
    let frames = spect.len() / MELS;
    let mut beat = vec![-1000.0f32; frames];
    let mut down = vec![-1000.0f32; frames];
    let starts = chunk_starts(frames);
    for (done, &start) in starts.iter().rev().enumerate() {
        let (lo, hi) = (start.max(0) as usize, ((start + CHUNK as isize) as usize).min(frames));
        let left = (-start).max(0) as usize;
        let right = (start + CHUNK as isize - frames as isize).clamp(0, BORDER as isize) as usize;
        let rows = left + (hi - lo) + right;
        let input: Vec<f32> = std::iter::repeat_n(0.0, left * MELS).chain(spect[lo * MELS..hi * MELS].iter().copied()).chain(std::iter::repeat_n(0.0, right * MELS)).collect();
        let (b, d) = model.forward(Tensor::<3>::from_data(TensorData::new(input, [1, rows, MELS]), device));
        let read = |t: Tensor<2>| async move { t.into_data_async().await.map_err(|e| format!("{e:?}"))?.try_to_vec::<f32>().map_err(|e| format!("{e:?}")) };
        let (b, d) = (read(b).await?, read(d).await?);
        // drop the border on both sides and write the rest where it belongs
        (BORDER..rows - BORDER).for_each(|i| {
            let at = start + i as isize;
            if (0..frames as isize).contains(&at) {
                beat[at as usize] = b[i];
                down[at as usize] = d[i];
            }
        });
        on_chunk(done + 1, starts.len());
    }
    Ok((beat, down))
}

// frames that are the max within +-3 frames and above zero (probability over a half), adjacent ones merged by their mean
fn peaks(logits: &[f32]) -> Vec<f64> {
    let n = logits.len();
    let local_max = |i: usize| logits[i.saturating_sub(3)..(i + 4).min(n)].iter().all(|&x| x <= logits[i]);
    let frames: Vec<usize> = (0..n).filter(|&i| logits[i] > 0.0 && local_max(i)).collect();
    let merged = frames.iter().skip(1).fold(frames.first().map(|&p| vec![(p as f64, 1usize)]).unwrap_or_default(), |mut acc, &p2| {
        let (p, c) = acc.last_mut().expect("seeded with the first peak");
        if p2 as f64 - *p <= 1.0 {
            *c += 1;
            *p += (p2 as f64 - *p) / *c as f64;
        } else {
            acc.push((p2 as f64, 1));
        }
        acc
    });
    merged.into_iter().map(|(p, _)| p).collect()
}

// beat this's minimal postprocessor: peak times in seconds, each downbeat moved onto its nearest beat, duplicates removed
pub fn raw_beats(beat: &[f32], down: &[f32]) -> (Vec<f64>, Vec<f64>) {
    let beats: Vec<f64> = peaks(beat).into_iter().map(|p| p / FPS).collect();
    let nearest = |t: f64| beats.iter().copied().min_by(|a, b| (a - t).abs().total_cmp(&(b - t).abs())).unwrap_or(t);
    let mut downs: Vec<f64> = peaks(down).into_iter().map(|p| nearest(p / FPS)).collect();
    downs.sort_by(f64::total_cmp);
    downs.dedup();
    (beats, downs)
}

// numpy's median: the mean of the middle two for an even count
fn median(v: &[f64]) -> f64 {
    let mut s = v.to_vec();
    s.sort_by(f64::total_cmp);
    match s.len() {
        0 => 0.0,
        n if n % 2 == 1 => s[n / 2],
        n => (s[n / 2 - 1] + s[n / 2]) / 2.0,
    }
}

fn diffs(v: &[f64]) -> Vec<f64> {
    v.windows(2).map(|w| w[1] - w[0]).collect()
}

// walk one period at a time and snap to a detection only when it lands close to where the beat should be,
// otherwise place the beat where it should be, so doubled, missing or shifted detections can't knock the grid off.
// returns the grid and how many detections it agreed with
fn track(beats: &[f64], anchor: f64, period: f64) -> (Vec<f64>, usize) {
    let last = beats[beats.len() - 1];
    let mut kept = vec![anchor];
    let (mut hits, mut period) = (0, period);
    while kept[kept.len() - 1] + 0.5 * period < last {
        let expected = kept[kept.len() - 1] + period;
        let i = beats.partition_point(|&b| b < expected);
        let nearest = beats[i.saturating_sub(1)..(i + 1).min(beats.len())]
            .iter()
            .copied()
            .reduce(|a, b| if (b - expected).abs() < (a - expected).abs() { b } else { a })
            .unwrap_or(expected);
        let hit = (nearest - expected).abs() < 0.15 * period;
        kept.push(if hit { nearest } else { expected });
        hits += hit as usize;
        // the period is the slope over the last 32 beats, slow enough to ride out shifts and still follow tempo changes
        let n = kept.len().min(33);
        if n > 8 {
            period = (kept[kept.len() - 1] - kept[kept.len() - n]) / (n - 1) as f64;
        }
    }
    (kept, hits)
}

fn track_both(beats: &[f64], negated: &[f64], anchor: f64, period: f64) -> (Vec<f64>, usize) {
    let ((forward, a), (backward, b)) = (track(beats, anchor, period), track(negated, -anchor, period));
    (backward[1..].iter().rev().map(|x| -x).chain(forward).collect(), a + b)
}

// the octave fix: the tracker flips octave in half time sections and sometimes slides a 16th off,
// so track out from every 4th detection and keep the grid that agrees with the most detections
pub fn normalize_beats(beats: &[f64]) -> Vec<f64> {
    if beats.len() < 2 {
        return beats.to_vec();
    }
    let period = median(&diffs(beats));
    let negated: Vec<f64> = beats.iter().rev().map(|b| -b).collect();
    beats
        .iter()
        .step_by(4)
        .map(|&a| track_both(beats, &negated, a, period))
        // the first best one, like python's max
        .min_by_key(|r| std::cmp::Reverse(r.1))
        .map(|(grid, _)| grid.into_iter().filter(|&b| b >= 0.0).collect())
        .unwrap_or_default()
}

// a value only takes over once it repeats hold times in a row
fn sticky(values: &[usize], hold: usize) -> Vec<usize> {
    (0..values.len())
        .scan(values[0], |current, i| {
            let run = &values[i..(i + hold).min(values.len())];
            if run.len() == hold && run.iter().all(|&v| v == run[0]) {
                *current = run[0];
            }
            Some(*current)
        })
        .collect()
}

// snap detected downbeats to beats, smooth their position in the bar, then put a 1 every 4 beats
pub fn rebuild_downbeats(beats: &[f64], downbeats: &[f64]) -> Vec<f64> {
    if downbeats.is_empty() || beats.len() < 3 {
        return downbeats.to_vec();
    }
    let idx: Vec<usize> = downbeats
        .iter()
        .map(|&d| {
            let i = beats.partition_point(|&b| b < d).clamp(1, beats.len() - 1);
            if (beats[i - 1] - d).abs() < (beats[i] - d).abs() { i - 1 } else { i }
        })
        .collect();
    // downbeats far from any grid beat came from a stretch where the tracker slid off, so they say nothing about the bar
    let tolerance = 0.15 * median(&diffs(beats));
    let close: Vec<usize> = idx.iter().zip(downbeats).filter(|&(&i, &d)| (beats[i] - d).abs() < tolerance).map(|(&i, _)| i).collect();
    let idx = if close.is_empty() { idx } else { close };
    let phases = sticky(&idx.iter().map(|i| i % 4).collect::<Vec<_>>(), 3);
    (0..beats.len())
        .filter(|&i| {
            let owner = idx.partition_point(|&x| x <= i).clamp(1, idx.len()) - 1;
            i % 4 == phases[owner]
        })
        .map(|i| beats[i])
        .collect()
}

// slope of beat time against beat index
pub fn fit_bpm(beats: &[f64]) -> f64 {
    let n = beats.len() as f64;
    let mean_i = (n - 1.0) / 2.0;
    let mean_t = beats.iter().sum::<f64>() / n;
    let cov: f64 = beats.iter().enumerate().map(|(i, t)| (i as f64 - mean_i) * (t - mean_t)).sum();
    let var: f64 = (0..beats.len()).map(|i| (i as f64 - mean_i).powi(2)).sum();
    60.0 / (cov / var)
}

// the first downbeat whose bar is at least 0.6 of the median bar loudness, which skips quiet intros
pub fn find_start(audio: &[f32], downbeats: &[f64]) -> f64 {
    let rms: Vec<f64> = downbeats
        .windows(2)
        .map(|w| {
            let (a, b) = ((w[0] * SAMPLE_RATE as f64) as usize, ((w[1] * SAMPLE_RATE as f64) as usize).min(audio.len()));
            let part = &audio[a.min(b)..b];
            (part.iter().map(|&x| (x as f64).powi(2)).sum::<f64>() / part.len().max(1) as f64).sqrt()
        })
        .collect();
    let cutoff = 0.6 * median(&rms);
    downbeats.iter().zip(&rms).find(|(_, r)| **r >= cutoff).map_or(downbeats.first().copied().unwrap_or(0.0), |(d, _)| *d)
}

// everything from 22050 hz mono samples to the game's grid
pub async fn analyze(model: &BeatThis, fb: &[f32], audio: &[f32], device: &Device, on_chunk: &dyn Fn(usize, usize)) -> Result<Analysis, String> {
    let spect = logmel(audio, fb);
    let (beat, down) = frame_logits(model, &spect, device, on_chunk).await?;
    let (raw_b, raw_d) = raw_beats(&beat, &down);
    let beats = if raw_b.len() > 2 { normalize_beats(&raw_b) } else { raw_b };
    let downbeats = rebuild_downbeats(&beats, &raw_d);
    Ok(Analysis {
        bpm: if beats.len() > 1 { (fit_bpm(&beats) * 100.0).round() / 100.0 } else { 0.0 },
        start: find_start(audio, &downbeats),
        duration: audio.len() as f64 / SAMPLE_RATE as f64,
        beats,
        downbeats,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunk_starts_match_split_piece() {
        // np.arange(-6, 11554 - 6, 1488), last moved to 11554 - 1494
        let s = chunk_starts(11554);
        assert_eq!(s.first(), Some(&-6));
        assert_eq!(s.last(), Some(&(11554 - 1494)));
        assert_eq!(s.len(), 8);
        assert_eq!(chunk_starts(1000), vec![-6]);
    }

    #[test]
    fn adjacent_peaks_merge_to_their_mean() {
        let mut l = vec![-5.0f32; 40];
        l[10] = 2.0;
        l[11] = 2.0;
        l[30] = 1.0;
        assert_eq!(peaks(&l), vec![10.5, 30.0]);
    }

    #[test]
    fn octave_flips_are_filled() {
        let full: Vec<f64> = (0..96).map(|i| i as f64 * 0.48).collect();
        let flipped: Vec<f64> = full[..32].iter().chain(full[32..64].iter().step_by(2)).chain(&full[64..]).copied().collect();
        let out = normalize_beats(&flipped);
        assert_eq!(out.len(), 96);
        assert!(out.iter().zip(&full).all(|(a, b)| (a - b).abs() < 1e-9));
    }

    #[test]
    fn a_stretch_slid_a_16th_off_stays_on_the_grid() {
        let full: Vec<f64> = (0..96).map(|i| i as f64 * 0.74).collect();
        let slid: Vec<f64> = full.iter().enumerate().map(|(i, b)| if (40..56).contains(&i) { b - 0.185 } else { *b }).collect();
        let out = normalize_beats(&slid);
        assert_eq!(out.len(), 96);
        assert!(out.iter().zip(&full).all(|(a, b)| (a - b).abs() < 1e-6));
    }
}
