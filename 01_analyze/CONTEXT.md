# 01_analyze - beat file to beat grid

One job: find beats, downbeats, bpm and the start bar of each beat.

## Inputs
- Working (this run): `../beats/` (any audio file)
- Reference (every run): the Beat This model `final0`, downloaded into the torch hub cache in your home directory on first run

Do NOT load: `../02_corpus/`, `../03_game/`.

## Process
1. If `beats/` holds no audio, stop and say so.
2. Run `python 01_analyze/analyze.py` for every beat, or `python 01_analyze/analyze.py beats/<file>` for one.
3. It converts to 44.1k stereo wav with ffmpeg, runs Beat This (beats and downbeats in seconds), fits bpm as the slope of beat time against beat index, and sets `start` to the first downbeat whose bar is at least 0.6 of the median bar loudness, which skips quiet intros.

## Outputs
- `output/<name>/audio.wav`
- `output/<name>/analysis.json`: `bpm`, `start`, `duration`, `beats`, `downbeats`

## Check
`analyze.py` writes `output/<name>/check.md`: `pass` when bpm is within 60 to 200, there are at least 16 beats and at least 4 downbeats. The real check is a person playing it in `03_game` and watching the orange dot land on the 1.
