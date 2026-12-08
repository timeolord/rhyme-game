# 01_analyze - beat file to beat grid

One job: find beats, downbeats, bpm and the start bar of each beat.

## Inputs
- Working (this run): `../beats/` (any audio file)
- Reference (every run): the Beat This model `final0`, downloaded into the torch hub cache in your home directory on first run

Do NOT load: `../02_corpus/`, `../03_game/`.

## Process
1. If `beats/` holds no audio, stop and say so.
2. Run `python 01_analyze/analyze.py` for every beat, or `python 01_analyze/analyze.py beats/<file>` for one.
3. It converts to 44.1k stereo wav with ffmpeg, runs Beat This (beats and downbeats in seconds), then cleans the result:
   - octave flips: in half time sections the tracker often follows every other beat (or doubles up). Beats that come too soon are dropped and gaps that are a whole multiple of the running period are filled, so the whole song stays on one beat level. Real tempo changes pass through because the reference period is a running median.
   - downbeats: each detected 1 is snapped to a beat and its position mod 4 is smoothed, a shift only counts once it repeats 3 times, then a 1 is placed every 4 beats. A lasting shift leaves one short bar where it happens.
   - bpm is the slope of beat time against beat index (the average), and `start` is `start` to the first downbeat whose bar is at least 0.6 of the median bar loudness, which skips quiet intros.

## Outputs
- `output/<name>/audio.wav`
- `output/<name>/analysis.json`: `bpm`, `start`, `duration`, `beats`, `downbeats`

## Check
`analyze.py` writes `output/<name>/check.md`: `pass` when bpm is within 60 to 200, there are at least 16 beats and at least 4 downbeats. The real check is a person playing it in `03_game` and watching the orange dot land on the 1.
