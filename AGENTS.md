# rhyme game

A quick and dirty freestyle game: drop in your own beat, get a beat grid from it, and rap to rhyming words that change every bar.

## Where things live

| Folder | What it holds |
|---|---|
| `beats/` | input shelf: the owner's beat files, any common audio format |
| `01_analyze/` | beat tracking with Beat This, writes a grid per beat |
| `02_corpus/` | rhyme groups from cmudict, filtered by word frequency |
| `03_game/` | the rust game that plays a beat and shows words on the grid |
| `04_web/` | the browser port for melkyway.ca/rhyme-game, analysis runs in the visitor's browser |
| `_shared/` | factory: how words map onto bars |
| `_tools/` | `links.py` checks every link and input path; `snap.fish <beat> <dir> <seconds>...` renders game frames to png on a headless x server |

`./play.fish [beat name]` does the whole thing: analyzes new beats, builds the corpus if missing, starts the game. Run single stages from the root inside the flake dev shell (`direnv allow` or `nix develop`).

## Route by what just happened

| If | Go to | Then stop at |
|---|---|---|
| a new beat landed in `beats/` | [01_analyze](01_analyze/CONTEXT.md) | its `check.md` |
| no `02_corpus/output/rhymes.json` yet | [02_corpus](02_corpus/CONTEXT.md) | its `check.md` |
| both checks pass | [03_game](03_game/CONTEXT.md) | playing it and hearing the grid line up |
| working on the website version | [04_web](04_web/CONTEXT.md) | the step's check in its plan |
| asked for status | `01_analyze/output/*/check.md`, `02_corpus/output/check.md` | report what exists |

## The one rule

Nothing moves to the next stage until the last one's check passes.
