# 02_corpus - cmudict to a word list

One job: list common English words with their phonemes and syllables, so the game can group them into perfect, slant and multisyllable rhymes.

## Inputs
- Reference (every run): the `cmudict` and `wordfreq` python packages, and the moby hyphenator (`$MOBY_HYPHENATOR`, a pinned download), all provided by the flake

Do NOT load: `../beats/`, `../01_analyze/`.

## Process
1. Run `python 02_corpus/build_rhymes.py [min_zipf]` (default 3.5, raise it for easier words, lower it for more).
2. Only alphabetic words of 3 letters or more are kept, most common first. Each keeps its first cmudict pronunciation with stress marks. The game does the grouping (`rhyme_key` in `03_game/src/scheme.rs`): a perfect rhyme is the phonemes from the stressed vowel to the end.
3. Every word is split into written syllables (`syllables.py`), always as many as cmudict says are spoken: the moby hyphenator's division when it agrees, else one derived from a base word moby has (re-ject-ed from re-ject, the ending its own syllable only when cmudict counts one), else a split at vowel groups. Each word also gets the index of its stressed syllable, the last primary stress (secondary only as a fallback), the one the rhyme starts on. Spelled out acronyms (more syllables than letters, or no vowel letter) are dropped.

## Outputs
- `output/rhymes.json`: a list of words, each `{"word": "information", "phones": "IH2 N F ER0 M EY1 SH AH0 N", "syllables": ["in", "for", "ma", "tion"], "stress": 2}`.

## Check
`build_rhymes.py` writes `output/check.md`: `pass` when the words make at least 200 perfect rhyme groups of 3 or more, every syllable split spells its word with no empty part, and under 10% of words needed the vowel fallback. It prints where the splits came from. Skim the printed sample for junk.
