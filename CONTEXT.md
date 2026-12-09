# pipeline

Two prep stages feed the game, and the game runs the tracker itself.

1. `01_analyze`: the tracker crate and its weights. Weights are exported once from pytorch; the crate turns a beat file into samples and a grid (bpm, beats, downbeats, start) whenever the game opens a new beat.
2. `02_corpus`: cmudict and wordfreq in, `rhymes.json` (common words with phonemes and syllables) out. Run once.
3. `03_game`: the beat menu, the tracker on a thread (a worker in the browser), playback and the words. Grids are stored per beat and reused until the beat or the analysis changes.
4. `04_web`: the page around the same game for the browser.

The automatic grid is a first guess. The game is where a person corrects it: tap tempo, shift the "1", move the start.
