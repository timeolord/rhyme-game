# exports beat this to onnx for the browser and checks onnxruntime gives the same beats as pytorch
# usage from the workspace root: python 04_web/export_onnx.py <checkpoint name> <wav to check against>
import sys
import time
from pathlib import Path

import numpy as np
import onnxruntime as ort
import soundfile as sf
import torch
from beat_this.inference import Audio2Beats, load_model, split_predict_aggregate
from beat_this.preprocessing import LogMelSpect

root = Path(__file__).resolve().parent.parent
out = root / "04_web" / "output"


class Frames(torch.nn.Module):
    # the model returns a dict, onnx wants plain outputs
    def __init__(self, model):
        super().__init__()
        self.model = model

    def forward(self, spect):
        p = self.model(spect)
        return p["beat"], p["downbeat"]


def export_model(checkpoint: str) -> Path:
    path = out / f"beat_this_{checkpoint}.onnx"
    model = Frames(load_model(checkpoint, "cpu"))
    torch.onnx.export(model, (torch.randn(1, 1500, 128),), str(path), input_names=["spect"], output_names=["beat", "downbeat"],
                      dynamic_axes={"spect": {1: "time"}, "beat": {1: "time"}, "downbeat": {1: "time"}}, opset_version=17, dynamo=False)
    return path


class LogMelPlain(torch.nn.Module):
    # beat this's log mel spectrogram rebuilt from plain ops, since torch can't export its complex valued stft:
    # reflect pad like a centered stft, a strided conv with a hann windowed dft basis for the real and imaginary
    # parts, magnitude divided by sqrt(n_fft) the way normalized="frame_length" hands it to torch.stft, then
    # torchaudio's own mel filterbank and log1p(1000 x)
    def __init__(self):
        super().__init__()
        ref = LogMelSpect()
        spec = ref.spect_class.spectrogram
        self.n_fft, self.hop = spec.n_fft, spec.hop_length
        window = spec.window.double()
        n = torch.arange(self.n_fft, dtype=torch.float64)
        k = torch.arange(self.n_fft // 2 + 1, dtype=torch.float64)
        angle = 2 * torch.pi * k[:, None] * n[None, :] / self.n_fft
        basis = torch.cat([torch.cos(angle), -torch.sin(angle)]) * window
        self.register_buffer("basis", (basis / self.n_fft**0.5).float()[:, None, :])
        self.register_buffer("fb", ref.spect_class.mel_scale.fb.clone())
        self.bins = self.n_fft // 2 + 1

    def forward(self, audio):
        x = torch.nn.functional.pad(audio[None, None, :], (self.n_fft // 2, self.n_fft // 2), mode="reflect")
        parts = torch.nn.functional.conv1d(x, self.basis, stride=self.hop)[0]
        mag = torch.sqrt(parts[: self.bins] ** 2 + parts[self.bins :] ** 2)
        return torch.log1p(1000 * (mag.T @ self.fb))


def export_logmel() -> Path:
    path = out / "logmel.onnx"
    torch.onnx.export(LogMelPlain(), (torch.randn(22050 * 10),), str(path), input_names=["audio"], output_names=["spect"],
                      dynamic_axes={"audio": {0: "samples"}, "spect": {0: "frames"}}, opset_version=17, dynamo=False)
    return path


def ort_frames(session, spect: torch.Tensor):
    # same chunking as beat this, with the model call swapped for onnxruntime
    def run(chunk):
        b, d = session.run(None, {"spect": chunk.numpy().astype(np.float32)})
        return {"beat": torch.from_numpy(b), "downbeat": torch.from_numpy(d)}
    p = split_predict_aggregate(spect=spect, chunk_size=1500, border_size=6, overlap_mode="keep_first", model=run)
    return p["beat"], p["downbeat"]


def main(checkpoint: str, wav: str) -> None:
    out.mkdir(parents=True, exist_ok=True)
    model_path, mel_path = export_model(checkpoint), export_logmel()
    print(f"model {model_path.name}: {model_path.stat().st_size / 1e6:.1f} MB, logmel: {mel_path.stat().st_size / 1e3:.0f} KB")

    signal, sr = sf.read(wav, dtype="float32")
    mono = signal.mean(axis=1) if signal.ndim > 1 else signal
    a2b = Audio2Beats(checkpoint, "cpu", dbn=False)
    spect_torch = a2b.signal2spect(mono.astype(np.float64), sr)

    # the onnx logmel only covers the 22050 hz mono part, resampling stays outside it (the browser resamples on decode)
    import soxr
    resampled = soxr.resample(mono, sr, 22050).astype(np.float32)
    mel = ort.InferenceSession(str(mel_path))
    spect_onnx = torch.from_numpy(mel.run(None, {"audio": resampled})[0])
    print(f"spectrogram frames torch {spect_torch.shape[0]} onnx {spect_onnx.shape[0]}, max abs diff {(spect_torch.float() - spect_onnx).abs().max():.2e}")

    t0 = time.time()
    beat_t, down_t = a2b.spect2frames(spect_torch)
    t_torch = time.time() - t0
    session = ort.InferenceSession(str(model_path))
    t0 = time.time()
    beat_o, down_o = ort_frames(session, spect_onnx)
    t_ort = time.time() - t0
    print(f"logits max abs diff beat {(beat_t - beat_o).abs().max():.2e} downbeat {(down_t - down_o).abs().max():.2e}")
    print(f"time for {len(mono) / sr:.0f}s of audio: torch {t_torch:.1f}s, onnxruntime {t_ort:.1f}s")

    bt, dt = a2b.frames2beats(beat_t, down_t)
    bo, do = a2b.frames2beats(beat_o, down_o)
    same = len(bt) == len(bo) and len(dt) == len(do) and np.allclose(bt, bo) and np.allclose(dt, do)
    print(f"beats torch {len(bt)} onnx {len(bo)}, downbeats torch {len(dt)} onnx {len(do)}, identical: {same}")


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2])
