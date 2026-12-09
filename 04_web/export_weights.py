# writes beat this's weights as half precision safetensors for the rust model, plus a fixture to check it against
# usage from the workspace root: python 04_web/export_weights.py <checkpoint name> <wav for the fixture> [f32]
# half precision by default, which halves the download; f32 is there to check the port without rounding in the way
import sys
from pathlib import Path

import numpy as np
import soundfile as sf
import torch
import soxr
from beat_this.inference import Audio2Beats, load_model
from beat_this.preprocessing import LogMelSpect
from safetensors.torch import save_file

root = Path(__file__).resolve().parent.parent
out = root / "04_web" / "output"


# a batch norm at inference is just a per channel scale and shift, so only those two go out
def fold_batch_norms(sd: dict) -> dict:
    norms = {k[: -len(".running_var")] for k in sd if k.endswith(".running_var")}
    def fold(p):
        scale = sd[p + ".weight"] / torch.sqrt(sd[p + ".running_var"] + 1e-5)
        return {p + ".scale": scale, p + ".shift": sd[p + ".bias"] - sd[p + ".running_mean"] * scale}
    kept = {k: v for k, v in sd.items() if not any(k.startswith(p + ".") for p in norms)}
    return kept | {k: v for p in sorted(norms) for k, v in fold(p).items()}


def main(checkpoint: str, wav: str, precision: str) -> None:
    out.mkdir(parents=True, exist_ok=True)
    model = load_model(checkpoint, "cpu")
    sd = {k: v for k, v in model.state_dict().items() if v.dtype.is_floating_point}
    cast = (lambda v: v.float().clone()) if precision == "f32" else (lambda v: v.half())
    weights = {k: cast(v).contiguous() for k, v in fold_batch_norms(sd).items()}
    # the mel filterbank rides along at full precision, so the browser builds the exact same spectrogram
    weights["logmel.fb"] = LogMelSpect().spect_class.mel_scale.fb.float().clone().contiguous()
    path = out / f"beat_this_{checkpoint}{'_f32' if precision == 'f32' else ''}.safetensors"
    save_file(weights, str(path))
    print(f"{path.name}: {len(weights)} tensors, {path.stat().st_size / 1e6:.1f} MB")

    # fixture: one full 1500 frame chunk from the middle of the song and pytorch's logits for it
    signal, sr = sf.read(wav, dtype="float32")
    a2b = Audio2Beats(checkpoint, "cpu")
    spect = a2b.signal2spect(signal.astype(np.float64), sr)
    mid = max(0, spect.shape[0] // 2 - 750)
    chunk = spect[mid : mid + 1500][None].float()
    with torch.inference_mode():
        p = model(chunk)
    save_file({"spect": chunk.contiguous(), "beat": p["beat"].contiguous(), "downbeat": p["downbeat"].contiguous()}, str(out / "fixture.safetensors"))
    print(f"fixture: spect {tuple(chunk.shape)} from frame {mid}")

    # the whole song at 22050 hz mono, resampled the way beat this does it, to check the full pipeline end to end
    mono = signal.mean(axis=1) if signal.ndim > 1 else signal
    audio = torch.from_numpy(soxr.resample(mono.astype(np.float64), sr, 22050).astype(np.float32))
    save_file({"audio": audio.contiguous()}, str(out / "song.safetensors"))
    print(f"song: {audio.shape[0] / 22050:.1f}s at 22050 hz")


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2], sys.argv[3] if len(sys.argv) > 3 else "f16")
