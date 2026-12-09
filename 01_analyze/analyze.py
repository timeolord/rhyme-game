# turns each beat in beats/ into a wav plus a beat grid json the game can read
# usage from the workspace root: python 01_analyze/analyze.py [beats/some_beat.mp3 ...]
import json
import subprocess
import sys
from functools import reduce
from pathlib import Path

import numpy as np
import soundfile as sf
from beat_this.inference import File2Beats

root = Path(__file__).resolve().parent.parent
audio_exts = {".mp3", ".wav", ".flac", ".ogg", ".m4a", ".aac", ".opus"}


def to_wav(src: Path, dst: Path) -> Path:
    subprocess.run(["ffmpeg", "-loglevel", "error", "-y", "-i", str(src), "-ac", "2", "-ar", "44100", str(dst)], check=True)
    return dst


def fit_bpm(beats: np.ndarray) -> float:
    # slope of beat time against beat index, the average tempo once beats are normalized
    return 60.0 / np.polyfit(np.arange(len(beats)), beats, 1)[0]


def track(beats: np.ndarray, anchor: float, period: float) -> tuple[list[float], int]:
    # walk forward one period at a time and snap to a detection only when it lands close to where the beat should be,
    # otherwise place the beat where it should be, so doubled, missing or shifted detections can't knock the grid off
    kept, hits = [anchor], 0
    while kept[-1] + 0.5 * period < beats[-1]:
        expected = kept[-1] + period
        i = int(np.searchsorted(beats, expected))
        nearest = min(beats[max(i - 1, 0):i + 1], key=lambda b: abs(b - expected))
        hit = abs(nearest - expected) < 0.15 * period
        kept.append(float(nearest) if hit else expected)
        hits += hit
        # the period is the slope over the last 32 beats, slow enough to ride out shifts and still follow tempo changes
        n = min(len(kept), 33)
        period = (kept[-1] - kept[-n]) / (n - 1) if n > 8 else period
    return kept, hits


def track_both(beats: np.ndarray, anchor: float, period: float) -> tuple[list[float], int]:
    (forward, a), (backward, b) = track(beats, anchor, period), track(-beats[::-1], -anchor, period)
    return [-x for x in backward[:0:-1]] + forward, a + b


def normalize_beats(beats: np.ndarray) -> np.ndarray:
    # the tracker flips octave in half time sections and sometimes slides a 16th off for a few bars, so lock one grid
    # onto the whole song: track out from several anchors and keep the grid that agrees with the most detections
    period = float(np.median(np.diff(beats)))
    grid = np.asarray(max((track_both(beats, float(a), period) for a in beats[::4]), key=lambda r: r[1])[0])
    return grid[grid >= 0]


def sticky(values: list[int], hold: int) -> list[int]:
    # a new value only takes over once it repeats hold times in a row, so one stray downbeat can't shift every bar after it
    def step(acc, i):
        current, out = acc
        run = values[i:i + hold]
        current = run[0] if len(run) == hold and len(set(run)) == 1 else current
        return current, out + [current]
    return reduce(step, range(len(values)), (values[0], []))[1]


def rebuild_downbeats(beats: np.ndarray, downbeats: np.ndarray) -> np.ndarray:
    # snap each detected downbeat to a beat, take its bar position as index mod 4, smooth that, then put a 1 every 4 beats
    idx = np.searchsorted(beats, downbeats).clip(1, len(beats) - 1)
    idx = np.where(np.abs(beats[idx - 1] - downbeats) < np.abs(beats[idx] - downbeats), idx - 1, idx)
    # downbeats far from any grid beat came from a stretch where the tracker slid off, so they say nothing about the bar
    close = np.abs(beats[idx] - downbeats) < 0.15 * float(np.median(np.diff(beats)))
    idx = idx[close] if close.any() else idx
    phases = sticky([int(i) % 4 for i in idx], 3)
    # each beat takes the phase of the most recent detected downbeat, the first one also covers the intro
    owner = np.searchsorted(idx, np.arange(len(beats)), side="right").clip(1, len(idx)) - 1
    return beats[[i for i in range(len(beats)) if i % 4 == phases[owner[i]]]]


def bar_rms(signal: np.ndarray, sr: int, downbeats: np.ndarray) -> list[float]:
    mono = signal.mean(axis=1) if signal.ndim > 1 else signal
    return [float(np.sqrt(np.mean(mono[int(a * sr):int(b * sr)] ** 2))) for a, b in zip(downbeats, downbeats[1:])]


def find_start(downbeats: np.ndarray, rms: list[float]) -> float:
    # first downbeat whose bar is about as loud as a typical bar, so quiet intros get skipped
    cutoff = 0.6 * float(np.median(rms)) if rms else 0.0
    return next((float(d) for d, r in zip(downbeats, rms) if r >= cutoff), float(downbeats[0]))


def check(bpm: float, beats: np.ndarray, downbeats: np.ndarray) -> str:
    problems = [p for ok, p in [(60 <= bpm <= 200, f"bpm {bpm:.1f} out of range"), (len(beats) >= 16, "fewer than 16 beats"), (len(downbeats) >= 4, "fewer than 4 downbeats")] if not ok]
    return "pass" if not problems else "fail: " + ", ".join(problems)


def analyze(src: Path, tracker: File2Beats) -> str:
    out = root / "01_analyze" / "output" / src.stem
    out.mkdir(parents=True, exist_ok=True)
    wav = to_wav(src, out / "audio.wav")
    raw_beats, raw_downbeats = (np.asarray(x) for x in tracker(str(wav)))
    beats = normalize_beats(raw_beats) if len(raw_beats) > 2 else raw_beats
    downbeats = rebuild_downbeats(beats, raw_downbeats) if len(raw_downbeats) and len(beats) > 2 else raw_downbeats
    signal, sr = sf.read(wav)
    bpm = fit_bpm(beats) if len(beats) > 1 else 0.0
    verdict = check(bpm, beats, downbeats)
    result = {"source": src.name, "bpm": round(bpm, 2), "start": find_start(downbeats, bar_rms(signal, sr, downbeats)) if len(downbeats) else 0.0, "duration": len(signal) / sr, "beats": beats.tolist(), "downbeats": downbeats.tolist()}
    (out / "analysis.json").write_text(json.dumps(result, indent=1))
    (out / "check.md").write_text(verdict + "\n")
    return f"{src.name}: {result['bpm']} bpm, start {result['start']:.2f}s, {verdict}"


def main(args: list[str]) -> None:
    sources = [Path(a) for a in args] or sorted(p for p in (root / "beats").iterdir() if p.suffix.lower() in audio_exts)
    if not sources:
        sys.exit("no beats found, drop audio files into beats/")
    tracker = File2Beats(checkpoint_path="final0", device="cpu", dbn=False)
    print("\n".join(analyze(s, tracker) for s in sources))


if __name__ == "__main__":
    main(sys.argv[1:])
