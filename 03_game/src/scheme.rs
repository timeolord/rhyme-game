// rhyme schemes: a grid of bars by beats where each cell is empty or a letter, plus how words get picked for each cell
use crate::grid::BEATS_PER_BAR;
use serde::Deserialize;

// one bar of a scheme, a cell per slot (beats times division), each empty or a rhyme letter
pub type Bar = Vec<Option<u8>>;

// division is slots per beat: 1 on the beat, 2 eighths, 3 triplets, 4 sixteenths
#[derive(Clone, PartialEq, Debug)]
pub struct Scheme {
    pub name: String,
    pub division: usize,
    pub bars: Vec<Bar>,
}

pub const DIVISIONS: [usize; 4] = [1, 2, 3, 4];

pub fn empty_bar(division: usize) -> Bar {
    vec![None; BEATS_PER_BAR * division]
}

// moves cells to a new division, keeping only the ones that sit exactly on a slot of the new one
pub fn remap(bars: &[Bar], from: usize, to: usize) -> Vec<Bar> {
    bars.iter()
        .map(|bar| (0..BEATS_PER_BAR * to).map(|j| ((j * from) % to == 0).then(|| bar.get(j * from / to).copied().flatten()).flatten()).collect())
        .collect()
}

// a capital letter rhymes, a digit 1 to 4 alliterates, '?' is a free word, '.' or 'X' is an empty cell
fn cell(c: u8) -> Option<Option<u8>> {
    match c {
        b'.' | b'X' => Some(None),
        b'A'..=b'Z' | b'1'..=b'4' | b'?' => Some(Some(c)),
        _ => None,
    }
}

// what a cell asks for: a rhyme, a word with the same starting sound, or any word
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Rhyme,
    Alliteration,
    Free,
}

pub fn kind(c: u8) -> Kind {
    match c {
        b'1'..=b'9' => Kind::Alliteration,
        b'?' => Kind::Free,
        _ => Kind::Rhyme,
    }
}

// grid form "...A/..B./...A/...B" spells out every slot of every bar, and the bar length sets the division
// (4 cells is one per beat, 12 is triplets); short form "AABB" puts each letter on beat 4
pub fn parse_pattern(p: &str) -> Option<(usize, Vec<Bar>)> {
    if p.contains('/') || p.contains('.') {
        let bars: Vec<&str> = p.split('/').collect();
        let len = bars[0].len();
        let division = len / BEATS_PER_BAR;
        let valid = len % BEATS_PER_BAR == 0 && DIVISIONS.contains(&division) && bars.iter().all(|b| b.len() == len);
        let cells: Option<Vec<Bar>> = bars.iter().map(|b| b.bytes().map(cell).collect()).collect();
        cells.filter(|_| valid).map(|c| (division, c))
    } else {
        let bars: Option<Vec<Bar>> = p.bytes().map(|c| cell(c).map(|l| vec![None, None, None, l])).collect();
        bars.filter(|b| !b.is_empty()).map(|b| (1, b))
    }
}

// one scheme per line, pattern then an optional name; blank lines, comments and malformed patterns are skipped
pub fn parse_schemes(text: &str) -> Vec<Scheme> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .filter_map(|l| {
            let (p, n) = l.split_once(char::is_whitespace).unwrap_or((l, ""));
            parse_pattern(p).map(|(division, bars)| Scheme { name: n.trim().to_string(), division, bars })
        })
        .collect()
}

pub fn pattern_text(bars: &[Bar]) -> String {
    bars.iter().map(|b| b.iter().map(|c| c.map_or('.', char::from)).collect::<String>()).collect::<Vec<_>>().join("/")
}

pub fn scheme_line(s: &Scheme) -> String {
    format!("{} {}", pattern_text(&s.bars), s.name).trim_end().to_string()
}

// rewrites the line holding a scheme of the same name, or appends one, leaving comments and every other line alone
pub fn upsert_line(text: &str, s: &Scheme) -> String {
    let same = |l: &str| parse_schemes(l).first().is_some_and(|o| o.name == s.name);
    let line = scheme_line(s);
    let lines: Vec<String> = text.lines().map(|l| if same(l) { line.clone() } else { l.to_string() }).collect();
    let lines = if text.lines().any(same) { lines } else { [lines, vec![line]].concat() };
    lines.join("\n") + "\n"
}

// same as upsert_line for the list in memory, returning where the scheme ended up
pub fn upsert(schemes: &[Scheme], s: Scheme) -> (Vec<Scheme>, usize) {
    match schemes.iter().position(|o| o.name == s.name) {
        Some(i) => (schemes.iter().enumerate().map(|(j, o)| if j == i { s.clone() } else { o.clone() }).collect(), i),
        None => ([schemes.to_vec(), vec![s]].concat(), schemes.len()),
    }
}

// a word from the corpus: its phonemes with stress marks, its written syllables and which of them is stressed (the
// rhyme starts there, and it lands on the beat)
#[derive(Deserialize)]
pub struct Word {
    pub word: String,
    pub phones: String,
    pub syllables: Vec<String>,
    pub stress: usize,
}

// words that share a sound, as indexes into the word list, most common first. sound is the stressed vowel for a rhyme
// or the first phoneme for alliteration, and keeps different letters of a scheme from sounding alike
pub struct Group {
    pub sound: String,
    pub words: Vec<usize>,
}

// how loose a rhyme may be: slant only matches the vowels, multi reaches back one more syllable before the stress
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Mode {
    pub slant: bool,
    pub multi: bool,
}

pub const PERFECT: Mode = Mode { slant: false, multi: false };

fn strip(p: &str) -> &str {
    p.trim_end_matches(|c: char| c.is_ascii_digit())
}

fn is_vowel(p: &str) -> bool {
    p.ends_with(|c: char| c.is_ascii_digit())
}

// the stressed vowel and what has to match for a rhyme: perfect is every phoneme from the stressed vowel on, slant
// keeps only the vowels, and multi puts the vowel of the syllable before the stress in front. a word with nothing
// before its stress has no multisyllable rhyme
pub fn rhyme_key(w: &Word, mode: Mode) -> Option<(String, String)> {
    let phones: Vec<&str> = w.phones.split(' ').collect();
    let vowels: Vec<usize> = (0..phones.len()).filter(|&i| is_vowel(phones[i])).collect();
    let at = *vowels.get(w.stress)?;
    let tail = phones[at..].iter().filter(|p| !mode.slant || is_vowel(p)).map(|p| strip(p));
    let before = if mode.multi { Some(vec![strip(phones[*vowels.get(w.stress.checked_sub(1)?)?])]) } else { Some(Vec::new()) }?;
    Some((strip(phones[at]).to_string(), before.into_iter().chain(tail).collect::<Vec<_>>().join(" ")))
}

// every group of at least 3 words, biggest first, in a fixed order so the same seed plans the same song
pub fn rhyme_groups(words: &[Word], mode: Mode) -> Vec<Group> {
    let by_key = words.iter().enumerate().filter_map(|(i, w)| rhyme_key(w, mode).map(|k| (k, i))).fold(std::collections::BTreeMap::<(String, String), Vec<usize>>::new(), |mut m, (k, i)| {
        m.entry(k).or_default().push(i);
        m
    });
    let mut groups: Vec<Group> = by_key.into_iter().filter(|(_, ws)| ws.len() >= 3).map(|((sound, _), words)| Group { sound, words }).collect();
    groups.sort_by_key(|g| std::cmp::Reverse(g.words.len()));
    groups
}

pub const MODES: [Mode; 4] = [PERFECT, Mode { slant: true, multi: false }, Mode { slant: false, multi: true }, Mode { slant: true, multi: true }];

// the most common words, like the and that, make dull alliteration and free words, so those pools skip them
const SKIP_COMMON: usize = 300;
// free words come from this many of the most common, so they stay familiar
const FREE_WORDS: usize = 4000;

// words grouped by their first phoneme, only words stressed on the first syllable and starting with a consonant, so the
// shared sound is the one that lands on the beat
pub fn onset_groups(words: &[Word]) -> Vec<Group> {
    let by_sound = words.iter().enumerate().skip(SKIP_COMMON).filter(|(_, w)| w.stress == 0).filter_map(|(i, w)| w.phones.split(' ').next().filter(|p| !is_vowel(p)).map(|p| (p.to_string(), i))).fold(
        std::collections::BTreeMap::<String, Vec<usize>>::new(),
        |mut m, (k, i)| {
            m.entry(k).or_default().push(i);
            m
        },
    );
    let mut groups: Vec<Group> = by_sound.into_iter().filter(|(_, ws)| ws.len() >= 3).map(|(sound, words)| Group { sound, words }).collect();
    groups.sort_by_key(|g| std::cmp::Reverse(g.words.len()));
    groups
}

// one group of common words for '?' cells
pub fn free_group(words: &[Word]) -> Group {
    Group { sound: String::new(), words: (SKIP_COMMON..FREE_WORDS.min(words.len())).collect() }
}

// every group the planner draws from: rhyme tiers strictest first, alliteration groups, and the free words
pub struct Pools<'a> {
    pub rhymes: Vec<&'a [Group]>,
    pub onsets: &'a [Group],
    pub free: &'a [Group],
}

impl<'a> Pools<'a> {
    fn tiers(&self, k: Kind) -> Vec<&'a [Group]> {
        match k {
            Kind::Rhyme => self.rhymes.clone(),
            Kind::Alliteration => vec![self.onsets],
            Kind::Free => vec![self.free],
        }
    }
}

// the groups of every mode, built once at startup
pub fn rhyme_tiers(words: &[Word]) -> Vec<(Mode, Vec<Group>)> {
    MODES.iter().map(|&m| (m, rhyme_groups(words, m))).collect()
}

// the mode's groups first, then looser ones for when a long song or a dense scheme uses up the strict ones: slant
// keeps a multisyllable rhyme going on its vowels, and plain slant is the last resort, as it has the most words
pub fn tiers_for(all: &[(Mode, Vec<Group>)], mode: Mode) -> Vec<&[Group]> {
    let order = [mode, Mode { slant: true, ..mode }, Mode { slant: true, multi: false }];
    let order: Vec<Mode> = order.iter().enumerate().filter(|(i, m)| !order[..*i].contains(m)).map(|(_, &m)| m).collect();
    order.iter().filter_map(|m| all.iter().find(|(o, _)| o == m).map(|(_, g)| g.as_slice())).collect()
}

pub fn mix(x: u64) -> u64 {
    let x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    let x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
    x ^ (x >> 31)
}

// syllables need room around their mark, so the screen never runs coarser than 8ths; finer schemes keep their split
pub fn display_division(scheme: &Scheme) -> usize {
    scheme.division.max(2)
}

// one syllable on the song's timeline
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Syllable<'a> {
    pub text: &'a str,
    pub letter: u8,
    pub stressed: bool,
    // which word of the song it belongs to, counting from 0
    pub word: usize,
}

// a run of blocks drawn from the picked schemes (all of them when none are picked), never the same one twice in a row
// when there is a choice. one block per bar is always enough, as no block is shorter than a bar
pub fn random_blocks<'a>(schemes: &'a [Scheme], picked: &[String], seed: u64, bars: usize) -> Vec<&'a Scheme> {
    let chosen: Vec<&Scheme> = schemes.iter().filter(|s| picked.contains(&s.name)).collect();
    let pool = if chosen.is_empty() { schemes.iter().collect() } else { chosen };
    let n = pool.len();
    (0..bars.max(1))
        .scan(usize::MAX, |last, b| {
            let pick = (mix(seed ^ 0x5bd1e995 ^ b as u64) as usize) % n;
            let pick = if pick == *last && n > 1 { (pick + 1) % n } else { pick };
            *last = pick;
            Some(pool[pick])
        })
        .collect()
}

// the song's timeline is in ticks fine enough for every split: 12 a beat holds 8ths, triplets and 16ths alike
pub const TICKS_PER_BEAT: usize = 12;
const TICKS_PER_BAR: usize = TICKS_PER_BEAT * BEATS_PER_BAR;

// every syllable of the song, one cell per tick. row 0 is the bar before the words start, so the first word's lead in
// syllables can reach back into it; row 1 is the first word bar. each row keeps the display division of its block, and
// which block it came from
pub struct Plan<'a> {
    pub divisions: Vec<usize>,
    pub blocks: Vec<usize>,
    pub cells: Vec<Option<Syllable<'a>>>,
    pub words: Vec<&'a str>,
}

impl<'a> Plan<'a> {
    pub fn empty() -> Self {
        Plan { divisions: Vec::new(), blocks: Vec::new(), cells: Vec::new(), words: Vec::new() }
    }

    fn row(&self, bar: isize) -> usize {
        ((bar + 1).max(0) as usize).min(self.divisions.len().saturating_sub(1))
    }

    // the split a bar is shown in; intro bars take the first block's, bars past the end the last one's
    pub fn division_of(&self, bar: isize) -> usize {
        self.divisions.get(self.row(bar)).copied().unwrap_or(2)
    }

    // which of the blocks handed to plan_words a bar belongs to
    pub fn block_of(&self, bar: isize) -> usize {
        self.blocks.get(self.row(bar)).copied().unwrap_or(0)
    }

    // bar counted from where words start (the bar before is -1) and a slot in it at that bar's division
    pub fn at(&self, bar: isize, slot: usize) -> Option<Syllable<'a>> {
        let div = self.division_of(bar);
        let tick = (bar + 1) * TICKS_PER_BAR as isize + (slot * TICKS_PER_BEAT / div) as isize;
        usize::try_from(tick).ok().filter(|_| slot < BEATS_PER_BAR * div).and_then(|i| self.cells.get(i).copied().flatten())
    }
}

// which block each bar is in, which of the given schemes that block plays (they repeat when there are fewer schemes
// than blocks), and the bar's row in that scheme
pub fn block_layout(schemes: &[&Scheme], bars: usize) -> Vec<(usize, usize, usize)> {
    (0..).map(|b| (b, b % schemes.len().max(1))).flat_map(|(b, s)| (0..schemes.get(s).map_or(1, |x| x.bars.len().max(1))).map(move |row| (b, s, row))).take(bars).collect()
}

// lays out every word of the song up front, syllable by syllable, so no word shows up twice and each word's stressed
// syllable sits on its scheme mark. the song is a run of blocks, each one of the given schemes in turn. block by block,
// each letter gets a group whose sound no other letter of its kind in the block took (so a and b never rhyme by
// accident, and 1 and 2 never start alike) and that still has enough unused words. then, mark by mark in time order, a
// word is taken whose syllables before the stress fit between the previous word and the mark; the syllables after the
// stress follow it, stopping short of the next mark, and no slot ever holds two syllables. a syllable steps by its own
// block's slot, and one that would land off the slots of a bar with another split is left off
pub fn plan_words<'a>(words: &'a [Word], pools: &Pools, seed: u64, schemes: &[&Scheme], bars: usize) -> Plan<'a> {
    let layout = block_layout(schemes, bars);
    let patterns: Vec<Vec<Bar>> = schemes.iter().map(|s| remap(&s.bars, s.division, display_division(s))).collect();
    let step_of = |s: usize| TICKS_PER_BEAT / display_division(schemes[s]);
    let first_scheme = layout.first().map_or(0, |l| l.1);
    let divisions: Vec<usize> = std::iter::once(first_scheme).chain(layout.iter().map(|l| l.1)).map(|s| display_division(schemes[s])).collect();
    // marks on the song's timeline: block, scheme, tick counted from the start of the bar before the words, letter
    let marks: Vec<(usize, usize, usize, u8)> = layout
        .iter()
        .enumerate()
        .flat_map(|(bar, &(block, s, row))| patterns[s][row].iter().enumerate().filter_map(move |(k, c)| c.map(|l| (block, s, (bar + 1) * TICKS_PER_BAR + k * step_of(s), l))))
        .collect();

    let mut plan = Plan { blocks: std::iter::once(first_scheme).chain(layout.iter().map(|l| l.1)).collect(), divisions, cells: vec![None; (bars + 1) * TICKS_PER_BAR], words: Vec::new() };
    let on_grid = |plan: &Plan, t: usize| t % TICKS_PER_BAR % (TICKS_PER_BEAT / plan.divisions[t / TICKS_PER_BAR]) == 0;
    let mut used = std::collections::HashSet::<usize>::new();
    let mut letters: Vec<u8> = Vec::new();
    let mut picks: Vec<&Group> = Vec::new();
    let mut picked_block = usize::MAX;
    // the first tick a new word may use, right after the last syllable placed
    let mut free_from = 0usize;
    for (i, &(block, s, at, letter)) in marks.iter().enumerate() {
        if block != picked_block {
            let cells: Vec<u8> = patterns[s].iter().flatten().flatten().copied().collect();
            letters = cells.clone();
            letters.sort();
            letters.dedup();
            let need = |l: u8| cells.iter().filter(|&&c| c == l).count();
            let unused = |g: &Group| g.words.iter().filter(|w| !used.contains(w)).count();
            let (start, step) = (mix(seed ^ block as u64) as usize, mix(seed ^ block as u64 ^ 0x9e3779b97f4a7c15) as usize);
            // a letter's first choice is spread over the tier so letters start far apart, and when the tier has nothing
            // left that fits, the next looser tier is tried
            let first = |li: usize, n: usize| (start + li * (1 + step % (n - 1).max(1))) % n.max(1);
            picks = letters.iter().enumerate().fold(Vec::new(), |picked, (li, &l)| {
                let tiers = pools.tiers(kind(l));
                let same_kind: Vec<&Group> = letters.iter().zip(&picked).filter(|(o, _)| kind(**o) == kind(l)).map(|(_, &p)| p).collect();
                let fits = |g: &&Group| same_kind.iter().all(|p| p.sound != g.sound) && unused(g) >= need(l);
                let pick = tiers.iter().find_map(|&t| (0..t.len()).map(|j| &t[(first(li, t.len()) + j) % t.len()]).find(fits)).unwrap_or(&tiers[0][first(li, tiers[0].len())]);
                [picked, vec![pick]].concat()
            });
            picked_block = block;
        }
        let g = picks[letters.iter().position(|&x| x == letter).unwrap_or(0)];
        let step = step_of(s);
        let next_mark = marks.get(i + 1).map_or(plan.cells.len(), |m| m.2);
        let room_before = at.saturating_sub(free_from) / step;
        // the most common unused words first, starting at a random spot among the first 12 so songs differ; free words
        // start anywhere in their pool, so they don't all come from the top
        let pool: Vec<usize> = g.words.iter().copied().filter(|w| !used.contains(w)).collect();
        if pool.is_empty() {
            continue;
        }
        let offset = (mix(seed.wrapping_add(at as u64) ^ letter as u64) as usize) % if kind(letter) == Kind::Free { pool.len() } else { pool.len().clamp(1, 12) };
        let order = pool.iter().cycle().skip(offset).take(pool.len());
        let pick = order.clone().find(|&&w| words[w].stress <= room_before).or_else(|| order.min_by_key(|&&w| words[w].stress)).copied().unwrap_or(pool[0]);
        used.insert(pick);
        let w = &words[pick];
        let word = plan.words.len();
        plan.words.push(&w.word);
        // syllable k sits k minus stress slots from the mark; ones that would run into the previous word, past the next
        // mark, or off the slots of their bar are left off (the stressed one is always on its mark, which is always free)
        w.syllables.iter().enumerate().for_each(|(k, text)| {
            if let Some(t) = (at + k * step).checked_sub(w.stress * step).filter(|&t| t >= free_from && t < next_mark && on_grid(&plan, t)) {
                plan.cells[t] = Some(Syllable { text, letter, stressed: k == w.stress, word });
            }
        });
        free_from = (at + (w.syllables.len() - w.stress) * step).min(next_mark);
    }
    plan
}

#[cfg(test)]
mod tests {
    use super::*;

    // 60 groups of 12 words over only 6 vowels, so accidental vowel clashes would be common without the rule. word w of
    // group g has w % 4 syllables before the stress and g % 2 after it, like a rhyme tail every word in a group shares,
    // and starts on one of 5 consonants, so the words stressed on their first syllable make alliteration groups
    const VOWELS: [&str; 6] = ["AA", "EY", "IY", "OW", "UW", "AY"];

    const CONSONANTS: [&str; 10] = ["B", "D", "F", "G", "K", "L", "M", "N", "P", "S"];

    fn fake_words() -> Vec<Word> {
        (0..60)
            .flat_map(|g| (0..12).map(move |w| (g, w)))
            .map(|(g, w)| {
                let phones = [CONSONANTS[(g + w) % 5].to_string()].into_iter().chain((0..w % 4).map(|_| "AH0".to_string())).chain([format!("{}1", VOWELS[g % VOWELS.len()]), CONSONANTS[g / VOWELS.len()].to_string()]).chain((0..g % 2).map(|_| "AH0".to_string()));
                Word { word: format!("{g}_{w}"), phones: phones.collect::<Vec<_>>().join(" "), syllables: (0..w % 4 + 1 + g % 2).map(|k| format!("{g}_{w}_{k}")).collect(), stress: w % 4 }
            })
            .collect()
    }

    fn group_of(text: &str) -> usize {
        text.split('_').next().unwrap().parse().unwrap()
    }

    // a syllable's name is g_w_k, and word w of group g starts on consonant (g + w) % 5
    fn onset_of(text: &str) -> usize {
        text.split('_').take(2).map(|n| n.parse::<usize>().unwrap()).sum::<usize>() % 5
    }

    fn plan_fake(schemes: &[&Scheme], seed: u64, bars: usize, check: impl Fn(&[Word], &Plan) -> bool) -> bool {
        let words = fake_words();
        let (rhymes, onsets, free) = (rhyme_groups(&words, PERFECT), onset_groups(&words), [free_group(&words)]);
        let plan = plan_words(&words, &Pools { rhymes: vec![&rhymes], onsets: &onsets, free: &free }, seed, schemes, bars);
        check(&words, &plan)
    }

    // every mark of every bar holds a stressed syllable of its letter; within each block the same letter shares a group,
    // different letters never share a group or a stressed vowel, the same digit shares a first sound and different
    // digits never do; no word repeats; and each word's syllables that made it onto the timeline are in order
    fn holds_for(schemes: &[&Scheme], seed: u64, bars: usize) -> bool {
        plan_fake(schemes, seed, bars, |_, plan| holds_in(plan, schemes, bars))
    }

    fn holds_in(plan: &Plan, schemes: &[&Scheme], bars: usize) -> bool {
        let layout = block_layout(schemes, bars);
        let pattern = |b: usize| remap(&schemes[layout[b].1].bars, schemes[layout[b].1].division, plan.division_of(b as isize))[layout[b].2].clone();
        let unique = plan.words.len() == plan.words.iter().collect::<std::collections::HashSet<_>>().len();
        let right_split = (0..bars).all(|b| plan.division_of(b as isize) == display_division(schemes[layout[b].1]) && plan.block_of(b as isize) == layout[b].1);
        let marks_hit = (0..bars).all(|b| pattern(b).iter().enumerate().all(|(s, &cell)| match (cell, plan.at(b as isize, s)) {
            (Some(l), Some(syl)) => syl.stressed && syl.letter == l,
            (Some(_), None) => false,
            (None, syl) => syl.is_none_or(|x| !x.stressed),
        }));
        let blocks_ok = (0..layout.last().map_or(0, |l| l.0 + 1)).all(|block| {
            let stressed: Vec<Syllable> = (0..bars).filter(|&b| layout[b].0 == block).flat_map(|b| (0..BEATS_PER_BAR * plan.division_of(b as isize)).filter_map(move |s| plan.at(b as isize, s))).filter(|x| x.stressed).collect();
            stressed.iter().all(|a| stressed.iter().all(|b| match (kind(a.letter), kind(b.letter), a.letter == b.letter) {
                (Kind::Rhyme, Kind::Rhyme, true) => group_of(a.text) == group_of(b.text),
                (Kind::Rhyme, Kind::Rhyme, false) => group_of(a.text) != group_of(b.text) && group_of(a.text) % VOWELS.len() != group_of(b.text) % VOWELS.len(),
                (Kind::Alliteration, Kind::Alliteration, same) => (onset_of(a.text) == onset_of(b.text)) == same,
                _ => true,
            }))
        });
        let in_order = (0..plan.words.len()).all(|w| {
            let parts: Vec<usize> = plan.cells.iter().flatten().filter(|x| x.word == w).map(|x| x.text.rsplit('_').next().unwrap().parse().unwrap()).collect();
            parts.windows(2).all(|p| p[1] == p[0] + 1)
        });
        unique && right_split && marks_hit && blocks_ok && in_order
    }

    fn holds(s: &Scheme) -> bool {
        (0..100u64).all(|seed| holds_for(&[s], mix(seed), 40))
    }

    #[test]
    fn every_template_holds_across_seeds_and_blocks() {
        let schemes = parse_schemes(include_str!("../../_shared/schemes.txt"));
        assert!(!schemes.is_empty());
        assert!(schemes.iter().all(holds));
    }

    #[test]
    fn internal_rhymes_and_four_letters_hold() {
        let (division, bars) = parse_pattern("A.BA/.CB./DA.D/ABCD").unwrap();
        assert!(holds(&Scheme { name: String::new(), division, bars }));
        let (division, bars) = parse_pattern("A..A..B..A../..C..B..C.../D.D.D.....A./AB.CD.......").unwrap();
        assert_eq!(division, 3);
        assert!(holds(&Scheme { name: String::new(), division, bars }));
    }

    // blocks of different splits and lengths in a row, each bar shown in its own block's split, and lead in syllables
    // that would land between the slots of the bar before are left off rather than drawn out of place
    #[test]
    fn mixed_blocks_hold() {
        let parse = |p: &str| {
            let (division, bars) = parse_pattern(p).unwrap();
            Scheme { name: String::new(), division, bars }
        };
        let (tri, quarter, sixteenth, eight) = (parse("A..A..B..A../..C..B..C.../D.D.D.....A./AB.CD......."), parse("AABB"), parse("...A...A...A...A/...B...B...B...B"), parse("...A/...A/...B/...B/...A/...A/...C/...C"));
        assert!((0..100u64).all(|seed| holds_for(&[&tri, &quarter, &sixteenth, &eight], mix(seed), 40)));
        assert!((0..100u64).all(|seed| holds_for(&[&sixteenth, &tri], mix(seed), 40)));
    }

    #[test]
    fn random_blocks_use_only_picked_schemes_and_never_repeat_in_a_row() {
        let schemes = parse_schemes(include_str!("../../_shared/schemes.txt"));
        let picked = vec![String::from("couplets"), String::from("triplet couplets"), String::from("double time")];
        let blocks = random_blocks(&schemes, &picked, 9, 60);
        assert!(blocks.iter().all(|b| picked.contains(&b.name)));
        assert!(blocks.windows(2).all(|w| w[0].name != w[1].name));
        assert!(picked.iter().all(|p| blocks.iter().any(|b| &b.name == p)));
        assert_eq!(random_blocks(&schemes, &[], 9, 60).len(), 60);
        assert!((0..20u64).all(|seed| holds_for(&random_blocks(&schemes, &picked, seed, 40), mix(seed), 40)));
    }

    #[test]
    fn alliteration_and_free_words_hold() {
        let (division, bars) = parse_pattern("1.?A/1..A/2.2B/?..B").unwrap();
        let s = Scheme { name: String::new(), division, bars };
        assert!((0..100u64).all(|seed| holds_for(&[&s], mix(seed), 16)));
        // alliteration words are stressed on their first syllable, so nothing leads in before the mark
        assert!(plan_fake(&[&s], 3, 16, |_, plan| (0..16).all(|b| plan.at(b, 0).is_some_and(|x| x.stressed && kind(x.letter) == Kind::Alliteration) || b % 4 > 1)));
    }

    #[test]
    fn quarter_schemes_show_in_eighths_with_lead_in_syllables() {
        let (division, bars) = parse_pattern("AABB").unwrap();
        let s = Scheme { name: String::new(), division, bars };
        assert_eq!(display_division(&s), 2);
        // the mark is beat 4, slot 6 of 8; some word in 8 bars has syllables before its stress in slots 4 and 5
        assert!(plan_fake(&[&s], 7, 8, |_, plan| (0..8).all(|b| plan.at(b, 6).is_some_and(|x| x.stressed)) && (0..8).any(|b| plan.at(b, 5).is_some_and(|x| !x.stressed))));
    }

    #[test]
    fn short_and_grid_forms_agree() {
        assert_eq!(parse_pattern("AXBB"), parse_pattern("...A/..../...B/...B"));
        assert_eq!(parse_pattern("AXBB").unwrap().1.len(), 4);
        // bars must share one length, and that length must be 4, 8, 12 or 16
        assert!(parse_pattern("A.....B...../A..").is_none());
        assert!(parse_pattern("A.../.../").is_none());
        assert!(parse_pattern("A....").is_none());
    }

    #[test]
    fn bad_lines_are_skipped() {
        let s = parse_schemes("# comment\n\nAABB couplets\nabab lowercase\n..A/...B short bar\nXAXA\nAB-AB nope\n");
        let got: Vec<&str> = s.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(got, vec!["couplets", ""]);
    }

    #[test]
    fn lines_round_trip_and_upsert_in_place() {
        let (division, bars) = parse_pattern("A.BA/.CB./DA.D/....").unwrap();
        let s = Scheme { name: String::from("inner"), division, bars };
        assert_eq!(parse_schemes(&scheme_line(&s)), vec![s.clone()]);
        let file = "# keep me\nAABB couplets\n";
        let added = upsert_line(file, &s);
        assert_eq!(added, "# keep me\nAABB couplets\nA.BA/.CB./DA.D/.... inner\n");
        let changed = Scheme { bars: parse_pattern("ABAB").unwrap().1, ..s };
        assert_eq!(upsert_line(&added, &changed), "# keep me\nAABB couplets\n...A/...B/...A/...B inner\n");
    }

    #[test]
    fn remap_keeps_only_cells_on_shared_slots() {
        let (_, bars) = parse_pattern("A.B./....").unwrap();
        let tri = remap(&bars, 1, 3);
        assert_eq!(pattern_text(&tri), "A.....B...../............");
        assert_eq!(remap(&tri, 3, 1), bars);
        // an eighth note offbeat has nowhere to go in triplets
        let (_, eighths) = parse_pattern(".A..B.../........").unwrap();
        assert_eq!(pattern_text(&remap(&eighths, 2, 3)), "......B...../............");
    }

    // needs the generated corpus, so it only runs when asked: cargo test -- --ignored
    #[test]
    #[ignore]
    fn real_corpus_never_repeats_over_a_long_song() {
        let words: Vec<Word> = serde_json::from_str(&std::fs::read_to_string("../02_corpus/output/rhymes.json").unwrap()).unwrap();
        let schemes = parse_schemes(include_str!("../../_shared/schemes.txt"));
        let modes = [false, true].into_iter().flat_map(|slant| [false, true].map(|multi| Mode { slant, multi }));
        modes.for_each(|mode| {
        let all = rhyme_tiers(&words);
        let (onsets, free) = (onset_groups(&words), [free_group(&words)]);
        let groups = Pools { rhymes: tiers_for(&all, mode), onsets: &onsets, free: &free };
        let bad: Vec<&str> = schemes.iter().filter(|s| !(0..20u64).all(|seed| {
            let plan = plan_words(&words, &groups, mix(seed), &[s], 120);
            let d = display_division(s);
            let pattern = remap(&s.bars, s.division, d);
            let filled = (0..120).all(|b| (0..BEATS_PER_BAR * d).all(|k| pattern[b % pattern.len()][k].is_none() || plan.at(b as isize, k).is_some_and(|x| x.stressed)));
            filled && plan.words.len() == plan.words.iter().collect::<std::collections::HashSet<_>>().len()
        })).map(|s| s.name.as_str()).collect();
        assert!(bad.is_empty(), "{mode:?} runs out on {bad:?}");
        });
    }
}
