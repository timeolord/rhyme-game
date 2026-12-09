# rhyme game

A quick and dirty freestyle game: drop in your own beat, get a beat grid from it, and rap to rhyming words that change every bar.

## Where things live

| Folder | What it holds |
|---|---|
| `beats/` | input shelf: the owner's beat files, any common audio format |
| `01_analyze/` | the beat tracker both builds share: a rust crate that decodes a beat and finds its grid, plus the weights export |
| `02_corpus/` | common words from cmudict with phonemes and syllables, which the game groups into rhymes |
| `03_game/` | the rust game, desktop and browser: beat menu, playback, words on the grid |
| `04_web/` | the page that hosts the game at melkyway.ca/rhyme-game, only what the browser forces to differ |
| `_shared/` | factory: how words map onto bars |
| `_tools/` | `links.py` checks every link and input path; `snap.fish <beat> <dir> <seconds>...` renders game frames to png on a headless x server; `hooks/pre-push` deploys the site whenever main is pushed |

`./play.fish [beat name] [--cpu]` does the whole thing: exports the tracker's weights and builds the corpus if missing, then starts the game, which analyzes beats from `beats/` itself. Run single stages from the root inside the flake dev shell (`direnv allow` or `nix develop`).

The desktop and browser builds are one codebase: if the browser can't do something, the desktop doesn't get a separate way of doing it.

## Route by what just happened

| If | Go to | Then stop at |
|---|---|---|
| the tracker or its weights change | [01_analyze](01_analyze/CONTEXT.md) | its checks, desktop and wasm grids agreeing |
| no `02_corpus/output/rhymes.json` yet | [02_corpus](02_corpus/CONTEXT.md) | its `check.md` |
| a new beat landed in `beats/`, or both are ready | [03_game](03_game/CONTEXT.md) | playing it and hearing the grid line up |
| working on the website version | [04_web](04_web/CONTEXT.md) | the step's check in its plan |
| asked for status | `01_analyze/output/` (weights, `*/analysis.json`), `02_corpus/output/check.md` | report what exists |

## The one rule

Nothing moves to the next stage until the last one's check passes.
