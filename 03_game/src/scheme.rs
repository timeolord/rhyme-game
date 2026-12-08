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

// a capital letter rhymes, '.' or 'X' is an empty cell
fn cell(c: u8) -> Option<Option<u8>> {
    match c {
        b'.' | b'X' => Some(None),
        b'A'..=b'Z' => Some(Some(c)),
        _ => None,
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

// a set of rhyming words and the phonemes they share, from the last stressed vowel on
#[derive(Deserialize)]
pub struct Group {
    pub key: String,
    pub words: Vec<String>,
}

fn vowel(g: &Group) -> &str {
    g.key.split(' ').next().unwrap_or("")
}

pub fn mix(x: u64) -> u64 {
    let x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    let x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
    x ^ (x >> 31)
}

// each block picks a group per letter in order, walking from a random spot past any group whose stressed vowel
// an earlier letter already took, so a and b never rhyme or slant rhyme by accident
fn group_for(groups: &[Group], seed: u64, block: usize, letter: u8) -> &Group {
    let n = groups.len();
    let start = (mix(seed ^ block as u64) % n as u64) as usize;
    let step = 1 + (mix(seed ^ block as u64 ^ 0x9e3779b97f4a7c15) % (n as u64 - 1)) as usize;
    let picks = (0..=(letter - b'A') as usize).fold(Vec::<usize>::new(), |picked, l| {
        let first = (start + l * step) % n;
        let free = |i: &usize| picked.iter().all(|&p| vowel(&groups[p]) != vowel(&groups[*i]));
        let pick = (0..n).map(|j| (first + j) % n).find(free).unwrap_or(first);
        [picked, vec![pick]].concat()
    });
    &groups[picks[picks.len() - 1]]
}

// none for an empty cell, otherwise the next unused word of that letter's group, counting cells in reading order within the block
pub fn word_for_cell<'a>(groups: &'a [Group], seed: u64, scheme: &Scheme, bar: usize, slot: usize) -> Option<&'a str> {
    let len = scheme.bars.len();
    let (block, pos) = (bar / len, bar % len);
    let letter = (*scheme.bars[pos].get(slot)?)?;
    let nth = scheme.bars[..pos].iter().flatten().chain(&scheme.bars[pos][..slot]).filter(|&&c| c == Some(letter)).count();
    let words = &group_for(groups, seed, block, letter).words;
    let offset = mix(seed.wrapping_add(block as u64)) as usize;
    Some(words[(offset + nth) % words.len().min(12)].as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    // 60 groups over only 6 vowels, so accidental vowel clashes would be common without the rule
    const VOWELS: [&str; 6] = ["AA", "EY", "IY", "OW", "UW", "AY"];

    fn fake_groups() -> Vec<Group> {
        (0..60).map(|g| Group { key: format!("{} T", VOWELS[g % VOWELS.len()]), words: (0..6).map(|w| format!("{g}_{w}")).collect() }).collect()
    }

    fn group_of(word: &str) -> usize {
        word.split('_').next().unwrap().parse().unwrap()
    }

    // same letter shares a group with distinct words, different letters never share a group or a stressed vowel
    fn follows(scheme: &Scheme, seed: u64, block: usize) -> bool {
        let groups = fake_groups();
        let len = scheme.bars.len();
        let slots = BEATS_PER_BAR * scheme.division;
        let cells: Vec<(Option<u8>, Option<&str>)> = (0..len)
            .flat_map(|b| (0..slots).map(move |k| (b, k)))
            .map(|(b, k)| (scheme.bars[b][k], word_for_cell(&groups, seed, scheme, block * len + b, k)))
            .collect();
        let pairs = (0..cells.len()).flat_map(|i| (i + 1..cells.len()).map(move |j| (i, j)));
        pairs.into_iter().all(|(i, j)| match (cells[i], cells[j]) {
            ((None, None), _) | (_, (None, None)) => true,
            ((Some(a), Some(x)), (Some(b), Some(y))) if a == b => group_of(x) == group_of(y) && x != y,
            ((Some(_), Some(x)), (Some(_), Some(y))) => group_of(x) != group_of(y) && group_of(x) % VOWELS.len() != group_of(y) % VOWELS.len(),
            _ => false,
        })
    }

    fn holds(s: &Scheme) -> bool {
        (0..200u64).all(|seed| (0..20).all(|block| follows(s, mix(seed), block)))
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
}
