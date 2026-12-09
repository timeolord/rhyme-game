# lists common words from the cmu pronouncing dictionary with their phonemes, each word split into syllables; the game
# groups them into rhymes itself, so perfect, slant and multisyllable rhymes all come from the same list
# usage from the workspace root: python 02_corpus/build_rhymes.py [min_zipf]
# needs MOBY_HYPHENATOR (the flake dev shell sets it) for the syllable divisions
import json
import os
import re
import sys
from collections import Counter, defaultdict
from pathlib import Path

import cmudict
from wordfreq import zipf_frequency

from syllables import load_moby, stress_syllable, syllables

root = Path(__file__).resolve().parent.parent
out = root / "02_corpus" / "output"


def rhyme_part(phones: list[str], stress: int) -> str:
    # everything from the stressed vowel onward, stress marks dropped, is what a perfect rhyme has to match
    vowels = [i for i, p in enumerate(phones) if p[-1].isdigit()]
    return " ".join(re.sub(r"\d", "", p) for p in phones[vowels[stress]:])


def build(min_zipf: float, moby: dict[str, list[str]]) -> tuple[list[dict], Counter]:
    words = {w: ps[0] for w, ps in cmudict.dict().items() if w.isalpha() and len(w) > 2 and zipf_frequency(w, "en") >= min_zipf}
    # spelled out acronyms like fyi or bbc have more spoken syllables than letters, or no vowel letter at all, so they
    # can't be split and make poor prompts
    words = {w: ps for w, ps in words.items() if sum(p[-1].isdigit() for p in ps) <= len(w) and re.search("[aeiouy]", w)}
    split = {w: syllables(w, phones, moby) for w, phones in words.items()}
    # most common first; stress is which syllable carries the last primary stress, the one that lands on the beat
    ordered = sorted(words, key=lambda w: -zipf_frequency(w, "en"))
    listed = [{"word": w, "phones": " ".join(words[w]), "syllables": split[w][0], "stress": stress_syllable(words[w])} for w in ordered]
    return listed, Counter(split[w][1] for w in ordered)


def main(args: list[str]) -> None:
    moby_path = os.environ.get("MOBY_HYPHENATOR")
    if not moby_path:
        sys.exit("MOBY_HYPHENATOR is not set, run inside the flake dev shell")
    words, sources = build(float(args[0]) if args else 3.5, load_moby(moby_path))
    out.mkdir(parents=True, exist_ok=True)
    (out / "rhymes.json").write_text(json.dumps(words, separators=(",", ":")))
    # perfect rhyme groups of 3 or more, the way the game builds them, so the check sees what the game will
    groups = defaultdict(list)
    for w in words:
        groups[rhyme_part(w["phones"].split(), w["stress"])].append(w)
    kept = sorted((g for g in groups.values() if len(g) >= 3), key=len, reverse=True)
    total = sum(sources.values())
    # every split has to spell the word and have the right count, and most should come from the dictionary
    exact = all("".join(w["syllables"]) == w["word"] and all(w["syllables"]) for w in words)
    problems = [p for ok, p in [(len(kept) >= 200, f"only {len(kept)} groups"), (exact, "a syllable split does not spell its word or has an empty part"), (sources["vowels"] / total < 0.1, f"{sources['vowels']} words split by the vowel fallback")] if not ok]
    verdict = "pass" if not problems else "fail: " + ", ".join(problems)
    (out / "check.md").write_text(verdict + "\n")
    print(f"{len(words)} words, {len(kept)} perfect rhyme groups, {verdict}")
    print("syllables from:", ", ".join(f"{k} {v} ({v / total:.1%})" for k, v in sources.most_common()))
    print("sample:", *(" ".join("-".join(w["syllables"]) for w in g[:6]) for g in kept[:5]), sep="\n  ")


if __name__ == "__main__":
    main(sys.argv[1:])
