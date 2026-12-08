# pipeline

Two independent prep stages feed the game.

1. `01_analyze`: beat file in, `audio.wav` and `analysis.json` (bpm, beats, downbeats, start) out.
2. `02_corpus`: cmudict and wordfreq in, `rhymes.json` (groups of rhyming common words) out. Run once.
3. `03_game`: reads one beat's output from 01 plus the corpus from 02.

The automatic grid is a first guess. The game is where a person corrects it: tap tempo, shift the "1", move the start.
