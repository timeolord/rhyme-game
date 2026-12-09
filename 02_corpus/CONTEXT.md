# 02_corpus - cmudict to rhyme groups

One job: group common English words by what has to match for a perfect rhyme.

## Inputs
- Reference (every run): the `cmudict` and `wordfreq` python packages, and the moby hyphenator (`$MOBY_HYPHENATOR`, a pinned download), all provided by the flake

Do NOT load: `../beats/`, `../01_analyze/`.

## Process
1. Run `python 02_corpus/build_rhymes.py [min_zipf]` (default 3.5, raise it for easier words, lower it for more).
2. Only alphabetic words of 3 letters or more are kept. The rhyme key is the phonemes from the last primary stressed vowel to the end (secondary stress only as a fallback), stress marks dropped. Groups smaller than 3 are dropped, words inside a group are sorted most common first.
3. Every word is split into written syllables (`syllables.py`), always as many as cmudict says are spoken: the moby hyphenator's division when it agrees, else one derived from a base word moby has (re-ject-ed from re-ject, the ending its own syllable only when cmudict counts one), else a split at vowel groups. Each word also gets the index of its stressed syllable, the one the rhyme starts on. Spelled out acronyms (more syllables than letters) are dropped.

## Outputs
- `output/rhymes.json`: a list of groups, each `{"key": "EY SH AH N", "words": [...], "syllables": [["in", "for", "ma", "tion"], ...], "stress": [2, ...]}`. The key's first phoneme is the stressed vowel, which the game uses to keep different scheme letters apart.

## Check
`build_rhymes.py` writes `output/check.md`: `pass` when there are at least 200 groups, every syllable split spells its word with no empty part, and under 10% of words needed the vowel fallback. It prints where the splits came from. Skim the printed sample for junk.
