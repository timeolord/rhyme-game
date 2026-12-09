# builds rhyme groups from the cmu pronouncing dictionary, keeping only common words, each word split into syllables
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


def rhyme_part(phones: list[str]) -> str:
    # everything from the last primary stressed vowel onward, stress marks dropped, is what has to match
    # secondary stress is skipped, otherwise "company" (final ee with secondary stress) rhymes with "see"
    stressed = [i for i, p in enumerate(phones) if p[-1] == "1"] or [i for i, p in enumerate(phones) if p[-1] == "2"] or [i for i, p in enumerate(phones) if p[-1].isdigit()] or [0]
    return " ".join(re.sub(r"\d", "", p) for p in phones[stressed[-1]:])


def build(min_zipf: float, moby: dict[str, list[str]]) -> tuple[list[dict], Counter]:
    words = {w: ps[0] for w, ps in cmudict.dict().items() if w.isalpha() and len(w) > 2 and zipf_frequency(w, "en") >= min_zipf}
    # spelled out acronyms like fyi have more spoken syllables than letters, so they can't be split and make poor prompts
    words = {w: ps for w, ps in words.items() if sum(p[-1].isdigit() for p in ps) <= len(w)}
    groups = defaultdict(list)
    for w, phones in words.items():
        groups[rhyme_part(phones)].append(w)
    split = {w: syllables(w, phones, moby) for w, phones in words.items()}
    # most common words first inside each group, biggest groups first overall; the key's first phoneme is the stressed
    # vowel, which the game uses to keep different letters of a scheme from sounding alike. each word also carries its
    # syllables and which of them is stressed, the one that lands on the beat
    def group(key: str, ws: list[str]) -> dict:
        ordered = sorted(ws, key=lambda w: -zipf_frequency(w, "en"))
        return {"key": key, "words": ordered, "syllables": [split[w][0] for w in ordered], "stress": [stress_syllable(words[w]) for w in ordered]}
    kept = sorted((group(k, g) for k, g in groups.items() if len(g) >= 3), key=lambda g: len(g["words"]), reverse=True)
    sources = Counter(split[w][1] for g in kept for w in g["words"])
    return kept, sources


def main(args: list[str]) -> None:
    moby_path = os.environ.get("MOBY_HYPHENATOR")
    if not moby_path:
        sys.exit("MOBY_HYPHENATOR is not set, run inside the flake dev shell")
    groups, sources = build(float(args[0]) if args else 3.5, load_moby(moby_path))
    out.mkdir(parents=True, exist_ok=True)
    (out / "rhymes.json").write_text(json.dumps(groups, indent=0))
    total = sum(sources.values())
    # every split has to spell the word and have the right count, and most should come from the dictionary
    exact = all("".join(s) == w and all(s) for g in groups for w, s in zip(g["words"], g["syllables"]))
    problems = [p for ok, p in [(len(groups) >= 200, f"only {len(groups)} groups"), (exact, "a syllable split does not spell its word or has an empty part"), (sources["vowels"] / total < 0.1, f"{sources['vowels']} words split by the vowel fallback")] if not ok]
    verdict = "pass" if not problems else "fail: " + ", ".join(problems)
    (out / "check.md").write_text(verdict + "\n")
    print(f"{len(groups)} groups, {sum(len(g['words']) for g in groups)} words, {verdict}")
    print("syllables from:", ", ".join(f"{k} {v} ({v / total:.1%})" for k, v in sources.most_common()))
    print("sample:", *(f"{g['key']:>14}  " + " ".join("-".join(s) for s in g["syllables"][:6]) for g in groups[:5]), sep="\n  ")


if __name__ == "__main__":
    main(sys.argv[1:])
