# turns each beat in beats/ into a wav plus a beat grid json the game can read
# usage from the workspace root: python 01_analyze/analyze.py [beats/some_beat.mp3 ...]
import json
import subprocess
import sys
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
    # slope of beat time against beat index is the period, robust to a few missed beats in the middle
    return 60.0 / np.polyfit(np.arange(len(beats)), beats, 1)[0]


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
    beats, downbeats = (np.asarray(x) for x in tracker(str(wav)))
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
