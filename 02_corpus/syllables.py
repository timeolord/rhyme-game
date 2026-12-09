# splits words into written syllables that match how many syllables cmudict says are spoken, and finds the stressed one.
# sources in order: the moby hyphenator's division, a division derived from a base word moby has (rejected from
# reject), then splitting at vowel groups, always forced to the spoken count
import re


def load_moby(path: str) -> dict[str, list[str]]:
    # one word per line, syllables split by 0xa5 in mac roman; phrases and hyphenated compounds are skipped
    out = {}
    for line in open(path, encoding="latin-1"):
        parts = [p.lower() for p in line.strip().split("\xa5")]
        word = "".join(parts)
        if word.isalpha():
            out.setdefault(word, parts)
    return out


def vowel_positions(phones: list[str]) -> list[int]:
    return [i for i, p in enumerate(phones) if p[-1].isdigit()]


def stress_syllable(phones: list[str]) -> int:
    # the syllable the rhyme starts on: the last primary stress, falling back like the rhyme key does
    vowels = vowel_positions(phones)
    for mark in ("1", "2"):
        marked = [i for i in vowels if phones[i][-1] == mark]
        if marked:
            return vowels.index(marked[-1])
    return 0


SUFFIXES = ["ings", "ing", "ers", "er", "est", "ed", "es", "s", "ly", "d", "ies", "ied"]


def candidate_bases(word: str, suffix: str) -> list[str]:
    stem = word[: -len(suffix)]
    out = [stem, stem + "e"]
    if len(stem) > 2 and stem[-1] == stem[-2]:
        out.append(stem[:-1])
    if suffix in ("ies", "ied"):
        out.append(stem + "y")
    return out


def derive(word: str, spoken: int, moby: dict[str, list[str]]) -> list[str] | None:
    # an inflected word from its base: keep the base's syllables as far as the spelling agrees, then the rest of the
    # word becomes its own syllable when cmudict counts one more, otherwise it joins the last one
    for suffix in SUFFIXES:
        if not word.endswith(suffix) or len(word) <= len(suffix) + 1:
            continue
        for base in candidate_bases(word, suffix):
            parts = moby.get(base)
            if not parts:
                continue
            joined = "".join(parts)
            common = next((i for i, (a, b) in enumerate(zip(joined, word)) if a != b), min(len(joined), len(word)))
            trimmed, total = [], 0
            for p in parts:
                take = max(0, min(len(p), common - total))
                if take:
                    trimmed.append(p[:take])
                total += len(p)
            rest = word[common:]
            if not trimmed or not rest:
                continue
            if spoken == len(trimmed) + 1:
                # a silent e at the end of the base belongs to the new syllable: a-bus-es, not a-buse-s
                if trimmed[-1].endswith("e") and len(trimmed[-1]) > 1 and rest[0] not in "aeiouy":
                    trimmed, rest = trimmed[:-1] + [trimmed[-1][:-1]], "e" + rest
                return trimmed + [rest]
            if spoken == len(trimmed):
                return trimmed[:-1] + [trimmed[-1] + rest]
    return None


def by_vowels(word: str, n: int) -> list[str]:
    # vowel letter groups, a final silent e not counting; split between groups, before the last consonant of a cluster
    # (ham-mer, sis-ter) or before a lone consonant (pa-per), then merge or cut evenly to land on exactly n parts
    groups = [m.span() for m in re.finditer(r"[aeiouy]+", word)]
    if len(groups) > 1 and word.endswith("e") and groups[-1] == (len(word) - 1, len(word)) and word[-2] not in "aeiouy":
        groups = groups[:-1]
    cuts = []
    for (_, end), (start, _) in zip(groups, groups[1:]):
        gap = start - end
        cuts.append(end if gap <= 1 else start - 1)
    while len(cuts) > n - 1:
        # drop the cut that leaves the shortest piece, it is most likely a spelling quirk rather than a syllable
        pieces = [b - a for a, b in zip([0] + cuts, cuts + [len(word)])]
        worst = min(range(len(cuts)), key=lambda i: min(pieces[i], pieces[i + 1]))
        cuts.pop(worst)
    if len(cuts) < n - 1:
        cuts = [round(len(word) * k / n) for k in range(1, n)]
    bounds = [0] + cuts + [len(word)]
    parts = [word[a:b] for a, b in zip(bounds, bounds[1:])]
    return parts if all(parts) else [word] + [""] * (n - 1)


def syllables(word: str, phones: list[str], moby: dict[str, list[str]]) -> tuple[list[str], str]:
    # the split and where it came from; it always has exactly as many parts as spoken syllables
    n = max(1, len(vowel_positions(phones)))
    parts = moby.get(word)
    if parts and len(parts) == n:
        return parts, "moby"
    derived = derive(word, n, moby)
    if derived and len(derived) == n and "".join(derived) == word:
        return derived, "derived"
    return by_vowels(word, n), "vowels"
