# 02_corpus - cmudict to rhyme groups

One job: group common English words by what has to match for a perfect rhyme.

## Inputs
- Reference (every run): the `cmudict` and `wordfreq` python packages, both bundled by the flake

Do NOT load: `../beats/`, `../01_analyze/`.

## Process
1. Run `python 02_corpus/build_rhymes.py [min_zipf]` (default 3.5, raise it for easier words, lower it for more).
2. Only alphabetic words of 3 letters or more are kept. The rhyme key is the phonemes from the last primary stressed vowel to the end (secondary stress only as a fallback), stress marks dropped. Groups smaller than 3 are dropped, words inside a group are sorted most common first.

## Outputs
- `output/rhymes.json`: a list of groups, each `{"key": "EY SH AH N", "words": [...]}`. The key's first phoneme is the stressed vowel, which the game uses to keep different scheme letters apart.

## Check
`build_rhymes.py` writes `output/check.md`: `pass` when there are at least 200 groups. Skim the printed sample for junk.
