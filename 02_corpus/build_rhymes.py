# builds rhyme groups from the cmu pronouncing dictionary, keeping only common words
# usage from the workspace root: python 02_corpus/build_rhymes.py [min_zipf]
import json
import re
import sys
from collections import defaultdict
from pathlib import Path

import cmudict
from wordfreq import zipf_frequency

root = Path(__file__).resolve().parent.parent
out = root / "02_corpus" / "output"


def rhyme_part(phones: list[str]) -> str:
    # everything from the last primary stressed vowel onward, stress marks dropped, is what has to match
    # secondary stress is skipped, otherwise "company" (final ee with secondary stress) rhymes with "see"
    stressed = [i for i, p in enumerate(phones) if p[-1] == "1"] or [i for i, p in enumerate(phones) if p[-1] == "2"] or [i for i, p in enumerate(phones) if p[-1].isdigit()] or [0]
    return " ".join(re.sub(r"\d", "", p) for p in phones[stressed[-1]:])


def build(min_zipf: float) -> list[dict]:
    words = {w: ps[0] for w, ps in cmudict.dict().items() if w.isalpha() and len(w) > 2 and zipf_frequency(w, "en") >= min_zipf}
    groups = defaultdict(list)
    for w, phones in words.items():
        groups[rhyme_part(phones)].append(w)
    # most common words first inside each group, biggest groups first overall; the key's first phoneme is the stressed vowel,
    # which the game uses to keep different letters of a scheme from sounding alike
    kept = ({"key": k, "words": sorted(g, key=lambda w: -zipf_frequency(w, "en"))} for k, g in groups.items() if len(g) >= 3)
    return sorted(kept, key=lambda g: len(g["words"]), reverse=True)


def main(args: list[str]) -> None:
    groups = build(float(args[0]) if args else 3.5)
    out.mkdir(parents=True, exist_ok=True)
    (out / "rhymes.json").write_text(json.dumps(groups, indent=0))
    verdict = "pass" if len(groups) >= 200 else f"fail: only {len(groups)} groups"
    (out / "check.md").write_text(verdict + "\n")
    print(f"{len(groups)} groups, {sum(len(g['words']) for g in groups)} words, {verdict}")
    print("sample:", *(f"{g['key']:>14}  " + " ".join(g["words"][:6]) for g in groups[:5]), sep="\n  ")


if __name__ == "__main__":
    main(sys.argv[1:])
