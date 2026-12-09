// everything drawn on screen: the scrolling bars, the seek bar, the scheme dropdown and the scheme editor
use crate::grid::{BEATS_PER_BAR, Grid, index_at, local_bpm, nearest_index, start_bar};
use crate::scheme::{Bar, DIVISIONS, Mode, Plan, Scheme, Syllable, empty_bar, remap};
use macroquad::prelude::*;

// how long rows take to glide up one slot when a new bar starts
const SCROLL_SECONDS: f64 = 0.25;
// upcoming bars shown below the playing one
const ROWS_AHEAD: usize = 3;
// the cells the editor offers: rhyme letters, alliteration digits and the free word
pub const LETTERS: [u8; 7] = [b'A', b'B', b'C', b'D', b'1', b'2', b'?'];

const BG: Color = Color::new(0.07, 0.07, 0.094, 1.0);
const PANEL: Color = Color::new(0.118, 0.118, 0.157, 1.0);
const HOVER: Color = Color::new(0.188, 0.188, 0.243, 1.0);
const EDGE: Color = Color::new(0.275, 0.275, 0.337, 1.0);

pub fn letter_color(letter: u8) -> Color {
    match letter {
        b'A' => ORANGE,
        b'B' => SKYBLUE,
        b'C' => LIME,
        b'D' => PINK,
        b'E' => YELLOW,
        b'F' => VIOLET,
        b'1' => Color::new(0.3, 0.85, 0.8, 1.0),
        b'2' => Color::new(1.0, 0.5, 0.42, 1.0),
        b'3' => Color::new(0.55, 0.65, 1.0, 1.0),
        b'4' => Color::new(0.85, 0.85, 0.45, 1.0),
        b'?' => Color::new(0.85, 0.85, 0.85, 1.0),
        _ => GRAY,
    }
}

fn dim(c: Color, by: f32) -> Color {
    Color { a: by, ..c }
}

fn centered(text: &str, y: f32, size: f32, color: Color) {
    let dims = measure_text(text, None, size as u16, 1.0);
    draw_text(text, (screen_width() - dims.width) / 2.0, y, size, color);
}

// sizes the font cache is warmed for; every size drawn gets snapped to one of these
const FONT_SIZES: std::ops::RangeInclusive<u16> = 10..=60;

// even sizes only, so the glyph cache stays small and is fully built before the first frame
fn font_size(size: f32) -> f32 {
    ((size / 2.0).floor() * 2.0).clamp(*FONT_SIZES.start() as f32, *FONT_SIZES.end() as f32)
}

// caching glyphs mid frame can rebuild the font texture under text already queued and garble it,
// so every printable character is cached at every even size before anything is drawn
pub fn warm_fonts() {
    let ascii: String = (' '..='~').collect();
    FONT_SIZES.step_by(2).for_each(|size| {
        measure_text(&ascii, None, size, 1.0);
    });
}

// the hint line along the bottom edge, shrunk to fit narrow windows
fn help_line(text: &str) {
    fitted(text, screen_width() / 2.0, screen_height() - 24.0, 16.0, screen_width() - 24.0, DARKGRAY);
}

// text centered on a point, shrunk if needed so it fits the given width
fn fitted(text: &str, cx: f32, cy: f32, size: f32, max_w: f32, color: Color) {
    let w = measure_text(text, None, size as u16, 1.0).width;
    let size = font_size(if w > max_w { size * max_w / w } else { size });
    let d = measure_text(text, None, size as u16, 1.0);
    draw_text(text, (cx - d.width / 2.0).round(), (cy + d.offset_y / 2.0).round(), size, color);
}

// brightness by slot: 0 is the playing bar, negative already played, positive coming up, fading out past the last slot
fn slot_alpha(s: f32) -> f32 {
    match s {
        s if s < -1.0 => 0.25 * (s + 2.0).max(0.0),
        s if s < 0.0 => 1.0 + 0.75 * s,
        s if s < 1.0 => 1.0 - 0.5 * s,
        s if s <= ROWS_AHEAD as f32 => 0.5,
        s => 0.5 * (ROWS_AHEAD as f32 + 1.0 - s).max(0.0),
    }
}

// a row is one bar with its slots spread evenly. each slot is a beat dot (on the beat), a small tick (between beats),
// or a syllable floating over a dot in its letter's color; a word's syllables are joined by a thin line in that color,
// its stressed syllable (the one on the scheme's mark) is bigger and brighter. bar is counted from where words start,
// negative for intro bars, which only get syllables when the first word's lead in reaches back into them
#[allow(clippy::too_many_arguments)]
fn draw_row(plan: &Plan, bar: isize, y: f32, alpha: f32, now: bool, in_slot: Option<usize>) {
    let div = plan.division_of(bar);
    let slots = BEATS_PER_BAR * div;
    let slot_w = (screen_width() - 80.0) / slots as f32;
    let cx = |s: usize| 40.0 + slot_w * (s as f32 + 0.5);
    let syl: Vec<Option<Syllable>> = (0..slots).map(|s| plan.at(bar, s)).collect();
    let taken: Vec<usize> = (0..slots).filter(|&s| syl[s].is_some()).collect();
    // a syllable may spread until halfway to the next one, or to the window edge
    let room = |s: usize| {
        let near = taken.iter().filter(|&&o| o != s).map(|&o| o.abs_diff(s) as f32 * slot_w / 2.0).fold(f32::MAX, f32::min);
        let edge = cx(s).min(screen_width() - cx(s)) - 8.0;
        2.0 * near.min(edge).min(slot_w * 2.0) - 6.0
    };
    // joins between syllables of the same word, under the dots
    (1..slots).for_each(|s| {
        if let (Some(a), Some(b)) = (syl[s - 1], syl[s]) {
            if a.word == b.word {
                draw_line(cx(s - 1), y + 14.0, cx(s), y + 14.0, 2.0, dim(letter_color(a.letter), alpha * 0.5));
            }
        }
    });
    // the rhythm line
    (0..slots).for_each(|s| {
        let lit = now && in_slot == Some(s);
        let played = now && in_slot.is_some_and(|i| i > s);
        let on_beat = s % div == 0;
        let base = match (syl[s], on_beat && s == 0) {
            (Some(x), _) => letter_color(x.letter),
            (None, true) => ORANGE,
            (None, false) => WHITE,
        };
        let color = if lit { base } else if played { dim(base, 0.5) } else if syl[s].is_some() { dim(base, alpha * 0.8) } else { dim(DARKGRAY, alpha) };
        let size = match (syl[s].map(|x| x.stressed), on_beat, lit) {
            (Some(true), _, true) | (None, true, true) => 14.0,
            (Some(false), _, true) | (None, false, true) => 9.0,
            (Some(true), _, false) | (None, true, false) => 8.0,
            (Some(false), _, false) => 6.0,
            (None, false, false) => 4.0,
        };
        draw_circle(cx(s), y + 14.0, size, color);
    });
    // the whole word above its syllables, centred over the ones in this row, so a split word still reads at a glance;
    // a word that is one syllable already reads as itself and gets no label
    let mut spans: Vec<(usize, usize, usize, u8)> = Vec::new();
    (0..slots).filter_map(|s| syl[s].map(|x| (s, x))).for_each(|(s, x)| match spans.last_mut() {
        Some(last) if last.0 == x.word => last.2 = s,
        _ => spans.push((x.word, s, s, x.letter)),
    });
    spans.iter().for_each(|&(word, from, to, letter)| {
        let whole = plan.words.get(word).copied().unwrap_or("");
        if from == to && syl[from].is_some_and(|x| x.text == whole) {
            return;
        }
        let playing = now && in_slot.is_some_and(|i| (from..=to).contains(&i));
        let width = cx(to) - cx(from) + slot_w;
        fitted(whole, (cx(from) + cx(to)) / 2.0, y - 40.0, 18.0, width, dim(letter_color(letter), alpha * if playing { 1.0 } else { 0.6 }));
    });
    // syllables float above their slot, shrinking when neighbours are close
    (0..slots).filter_map(|s| syl[s].map(|x| (s, x))).for_each(|(s, x)| {
        let landing = now && in_slot == Some(s);
        let (size, fade) = if x.stressed { (36.0, 1.0) } else { (26.0, 0.75) };
        let color = if landing { WHITE } else { dim(letter_color(x.letter), alpha * fade) };
        fitted(x.text, cx(s), y - 12.0, if landing { size * 1.2 } else { size }, room(s), color);
    });
}

pub fn draw_frame(g: &Grid, plan: &Plan, name: &str, pos: f64, status: &str) {
    clear_background(BG);
    let h = screen_height();
    let bar = index_at(&g.downbeats, pos);
    // beats since the 1 (long bars keep the last beat lit), then the slot inside that beat from how far through it we are
    let beat = index_at(&g.beats, pos);
    let in_bar = bar.and_then(|b| beat.map(|i| i.saturating_sub(nearest_index(&g.beats, g.downbeats[b])).min(BEATS_PER_BAR - 1)));
    let through = beat.and_then(|i| g.beats.get(i + 1).map(|next| ((pos - g.beats[i]) / (next - g.beats[i])).clamp(0.0, 0.999)));
    let first = start_bar(g);
    let n = bar.unwrap_or(0);
    let div = plan.division_of(n as isize - first as isize);
    let in_slot = in_bar.map(|k| k * div + (through.unwrap_or(0.0) * div as f64) as usize);

    // eased glide right after each 1: rows start one slot low and settle into place
    let since = bar.map_or(SCROLL_SECONDS, |b| pos - g.downbeats[b]);
    let p = (since / SCROLL_SECONDS).clamp(0.0, 1.0) as f32;
    let lag = (1.0 - p).powi(3);
    // rows are tall enough for the whole word, its syllables and the rhythm line, with a clear gap between rows
    let (y_now, spacing) = (h * 0.3, h * 0.135);

    (n.saturating_sub(2)..=n + ROWS_AHEAD + 1).filter(|&k| k < g.downbeats.len().max(1)).for_each(|k| {
        let slot = k as f32 - n as f32 + lag;
        let alpha = slot_alpha(slot);
        if alpha > 0.0 {
            draw_row(plan, k as isize - first as isize, (y_now + slot * spacing).round(), alpha, bar == Some(k), in_slot);
        }
    });

    if n < first || bar.is_none() {
        let left = first - n;
        centered(&format!("intro, words in {} bar{}", left, if left == 1 { "" } else { "s" }), seek_bar().y - 26.0, 26.0, GRAY);
    }

    let name = if name.is_empty() { "unnamed" } else { name };
    centered(&format!("{:.1} bpm   {}   {}", local_bpm(g, pos), name, status), h - 64.0, 22.0, GRAY);
}

// the seek bar spans the window minus room for the time labels on each side
pub struct SeekBar {
    pub x: f32,
    pub y: f32,
    pub w: f32,
}

pub fn seek_bar() -> SeekBar {
    SeekBar { x: 80.0, y: screen_height() - 98.0, w: screen_width() - 160.0 }
}

pub fn on_seek_bar(b: &SeekBar, (mx, my): (f32, f32)) -> bool {
    mx >= b.x - 10.0 && mx <= b.x + b.w + 10.0 && (my - b.y).abs() < 16.0
}

pub fn seek_time(b: &SeekBar, mx: f32, duration: f64) -> f64 {
    ((mx - b.x) / b.w).clamp(0.0, 1.0) as f64 * duration
}

pub fn clock(t: f64) -> String {
    format!("{}:{:02}", t as u64 / 60, t as u64 % 60)
}

pub fn draw_seek_bar(b: &SeekBar, g: &Grid, pos: f64, duration: f64, dragging: bool) {
    let at = |t: f64| b.x + (t / duration).clamp(0.0, 1.0) as f32 * b.w;
    draw_rectangle(b.x, b.y - 3.0, b.w, 6.0, Color::from_rgba(60, 60, 70, 255));
    draw_rectangle(b.x, b.y - 3.0, at(pos) - b.x, 6.0, GRAY);
    // orange tick where the words start
    draw_rectangle(at(g.start) - 1.0, b.y - 9.0, 2.0, 18.0, ORANGE);
    draw_circle(at(pos), b.y, if dragging { 10.0 } else { 7.0 }, WHITE);
    draw_text(&clock(pos), 20.0, b.y + 6.0, 20.0, GRAY);
    draw_text(&clock(duration), b.x + b.w + 16.0, b.y + 6.0, 20.0, GRAY);
}

fn draw_button(r: Rect, label: &str, mouse: Vec2, active: bool) {
    draw_rectangle(r.x, r.y, r.w, r.h, if r.contains(mouse) || active { HOVER } else { PANEL });
    draw_rectangle_lines(r.x, r.y, r.w, r.h, 1.0, if active { ORANGE } else { EDGE });
    fitted(label, r.x + r.w / 2.0, r.y + r.h / 2.0, 20.0, r.w - 8.0, WHITE);
}

// the controls along the bottom, a button for everything that used to be a hotkey (keys clash with browser
// shortcuts, like firefox searching the page as you type)
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Control {
    PlayPause,
    Restart,
    Tap,
    OneEarlier,
    OneLater,
    StartEarlier,
    StartLater,
    Half,
    Double,
    NewWords,
    AutoGrid,
}

const CONTROLS: [Control; 11] = [
    Control::PlayPause,
    Control::Restart,
    Control::Tap,
    Control::OneEarlier,
    Control::OneLater,
    Control::StartEarlier,
    Control::StartLater,
    Control::Half,
    Control::Double,
    Control::NewWords,
    Control::AutoGrid,
];

// a wider gap before these, to group playback, tapping, the 1, the start, the speed, and the words
const GROUP_STARTS: [Control; 5] = [Control::Tap, Control::OneEarlier, Control::StartEarlier, Control::Half, Control::NewWords];

fn control_label(c: Control, playing: bool) -> &'static str {
    match c {
        Control::PlayPause if playing => "pause",
        Control::PlayPause => "play",
        Control::Restart => "restart",
        Control::Tap => "tap",
        Control::OneEarlier => "< 1",
        Control::OneLater => "1 >",
        Control::StartEarlier => "< start",
        Control::StartLater => "start >",
        Control::Half => "half",
        Control::Double => "double",
        Control::NewWords => "new words",
        Control::AutoGrid => "auto grid",
    }
}

// what a button does, shown in the status line while the mouse is over it
pub fn control_hint(c: Control) -> &'static str {
    match c {
        Control::PlayPause => "play or pause the beat",
        Control::Restart => "back to the start of the beat",
        Control::Tap => "click in time with the beat, first click on the 1, 4 clicks or more set the tempo by hand",
        Control::OneEarlier => "move the 1 a beat earlier",
        Control::OneLater => "move the 1 a beat later",
        Control::StartEarlier => "start the words a bar earlier",
        Control::StartLater => "start the words a bar later",
        Control::Half => "half time, every two bars become one",
        Control::Double => "double time, every bar becomes two",
        Control::NewWords => "a fresh set of rhyme words",
        Control::AutoGrid => "drop taps and nudges, back to the analyzed grid",
    }
}

// one row along the bottom, each button as wide as its label (play and pause share the wider one so nothing jumps),
// scaled down as a whole when the window is too narrow
fn control_rects() -> (Vec<(Control, Rect)>, f32) {
    let (pad, gap, group_gap, h) = (14.0, 6.0, 18.0, 30.0);
    let width = |c: Control| measure_text(control_label(c, c == Control::PlayPause), None, 18, 1.0).width + 2.0 * pad;
    let space = |c: Control| if GROUP_STARTS.contains(&c) { group_gap } else { gap };
    let total: f32 = CONTROLS.iter().map(|&c| width(c)).sum::<f32>() + CONTROLS[1..].iter().map(|&c| space(c)).sum::<f32>();
    let scale = ((screen_width() - 24.0) / total).min(1.0);
    let x0 = (screen_width() - total * scale) / 2.0;
    let y = screen_height() - 46.0;
    let rects = CONTROLS
        .iter()
        .scan(x0, |x, &c| {
            let left = *x + if c == CONTROLS[0] { 0.0 } else { space(c) * scale };
            *x = left + width(c) * scale;
            Some((c, Rect::new(left, y, width(c) * scale, h)))
        })
        .collect();
    (rects, scale)
}

pub fn control_at(mouse: Vec2) -> Option<Control> {
    control_rects().0.into_iter().find(|(_, r)| r.contains(mouse)).map(|(c, _)| c)
}

// tapping lights the tap button while a run of taps is going
pub fn draw_controls(playing: bool, tapping: bool, mouse: Vec2) {
    let (rects, scale) = control_rects();
    rects.into_iter().for_each(|(c, r)| {
        let active = c == Control::Tap && tapping;
        draw_rectangle(r.x, r.y, r.w, r.h, if r.contains(mouse) || active { HOVER } else { PANEL });
        draw_rectangle_lines(r.x, r.y, r.w, r.h, 1.0, if active { ORANGE } else { EDGE });
        fitted(control_label(c, playing), r.x + r.w / 2.0, r.y + r.h / 2.0, 18.0 * scale.max(0.7), r.w - 4.0, WHITE);
    });
}

// the scheme dropdown in the top right, and the edit button beside it
pub fn dropdown_button() -> Rect {
    Rect::new(screen_width() - 250.0, 14.0, 236.0, 32.0)
}

pub fn edit_button() -> Rect {
    Rect::new(screen_width() - 320.0, 14.0, 60.0, 32.0)
}

pub fn dropdown_item(i: usize) -> Rect {
    let b = dropdown_button();
    Rect::new(b.x, b.y + b.h * (i + 1) as f32, b.w, b.h)
}

// the box at the right end of a scheme's row in the game's dropdown, ticked when random may pick it
pub fn random_box(i: usize) -> Rect {
    let r = dropdown_item(i);
    Rect::new(r.x + r.w - 28.0, r.y + 7.0, 18.0, 18.0)
}

// which scheme's box a click hit, with the list open
pub fn random_box_at(count: usize, mouse: Vec2) -> Option<usize> {
    (0..count).find(|&i| random_box(i).contains(mouse))
}

// what the game's dropdown adds to the editor's: a box per scheme and a last item that plays the ticked ones at random
pub struct RandomView<'a> {
    pub picked: &'a [String],
    pub on: bool,
}

// a click toggles the list on the button, picks a scheme on an item, and closes the list anywhere else
pub fn dropdown_click(open: bool, selected: usize, count: usize, mouse: Vec2) -> (bool, usize) {
    match (dropdown_button().contains(mouse), open) {
        (true, _) => (!open, selected),
        (false, true) => (false, (0..count).find(|&i| dropdown_item(i).contains(mouse)).unwrap_or(selected)),
        (false, false) => (false, selected),
    }
}

// a tiny picture of the scheme: one row per bar, one square per beat, colored by letter
fn draw_mini(bars: &[Bar], x: f32, y: f32) {
    bars.iter().take(4).enumerate().for_each(|(r, bar)| {
        let w = 28.0 / bar.len() as f32;
        bar.iter().enumerate().for_each(|(k, c)| {
            draw_rectangle(x + k as f32 * w, y + r as f32 * 7.0, (w - 1.0).max(1.0), 6.0, c.map_or(Color::from_rgba(55, 55, 66, 255), letter_color));
        });
    });
}

fn draw_scheme_label(s: &Scheme, r: Rect) {
    draw_mini(&s.bars, r.x + 10.0, r.y + 3.0);
    draw_text(if s.name.is_empty() { "unnamed" } else { &s.name }, r.x + 48.0, r.y + 21.0, 20.0, GRAY);
}

fn draw_random_label(picked: usize, r: Rect) {
    draw_text("?", r.x + 18.0, r.y + 23.0, 26.0, ORANGE);
    draw_text(&format!("random, {picked} ticked"), r.x + 48.0, r.y + 21.0, 20.0, GRAY);
}

pub fn draw_dropdown(schemes: &[Scheme], selected: usize, open: bool, random: Option<&RandomView>, mouse: Vec2) {
    let b = dropdown_button();
    let ticked = random.map_or(0, |v| schemes.iter().filter(|s| v.picked.contains(&s.name)).count());
    draw_rectangle(b.x, b.y, b.w, b.h, if b.contains(mouse) || open { HOVER } else { PANEL });
    draw_rectangle_lines(b.x, b.y, b.w, b.h, 1.0, EDGE);
    match random {
        Some(v) if v.on => draw_random_label(ticked, b),
        _ => draw_scheme_label(&schemes[selected], b),
    }
    draw_text(if open { "^" } else { "v" }, b.x + b.w - 20.0, b.y + 21.0, 20.0, GRAY);
    if open {
        let on = random.is_some_and(|v| v.on);
        schemes.iter().enumerate().for_each(|(i, s)| {
            let r = dropdown_item(i);
            draw_rectangle(r.x, r.y, r.w, r.h, if r.contains(mouse) { HOVER } else { PANEL });
            if i == selected && !on {
                draw_rectangle(r.x, r.y, 3.0, r.h, ORANGE)
            }
            draw_scheme_label(s, r);
            if let Some(v) = random {
                let x = random_box(i);
                draw_rectangle(x.x, x.y, x.w, x.h, if x.contains(mouse) { HOVER } else { BG });
                draw_rectangle_lines(x.x, x.y, x.w, x.h, 1.0, EDGE);
                if v.picked.contains(&s.name) {
                    draw_rectangle(x.x + 4.0, x.y + 4.0, x.w - 8.0, x.h - 8.0, ORANGE);
                }
            }
        });
        if random.is_some() {
            let r = dropdown_item(schemes.len());
            draw_rectangle(r.x, r.y, r.w, r.h, if r.contains(mouse) { HOVER } else { PANEL });
            if on {
                draw_rectangle(r.x, r.y, 3.0, r.h, ORANGE)
            }
            draw_line(r.x, r.y, r.x + r.w, r.y, 1.0, EDGE);
            draw_random_label(ticked, r);
        }
        let last = dropdown_item(schemes.len() - usize::from(random.is_none()));
        draw_rectangle_lines(b.x, b.y, b.w, last.y + last.h - b.y, 1.0, EDGE);
    }
}

// the scheme editor: a grid of 4 bars by however many slots the split gives, painted with a letter brush
#[derive(Clone)]
pub struct Editor {
    pub bars: Vec<Bar>,
    pub division: usize,
    pub brush: Option<u8>,
    pub name: String,
    pub template: usize,
    pub menu_open: bool,
    pub note: String,
}

pub enum EditorAction {
    Nothing,
    Play,
    Save,
    Close,
}

pub fn new_editor(schemes: &[Scheme], current: usize) -> Editor {
    let s = &schemes[current];
    Editor { bars: four_bars(&s.bars, s.division), division: s.division, brush: Some(b'A'), name: String::new(), template: current, menu_open: false, note: String::new() }
}

// the editor always works on exactly 4 bars, padding or cutting whatever it starts from
fn four_bars(bars: &[Bar], division: usize) -> Vec<Bar> {
    (0..4).map(|i| bars.get(i).cloned().unwrap_or_else(|| empty_bar(division))).collect()
}

const SPLIT_NAMES: [&str; 4] = ["quarter", "8th", "triplet", "16th"];
const GRID_W: f32 = 480.0;
const CELL_H: f32 = 46.0;
const ROW_GAP: f32 = 8.0;

fn grid_x() -> f32 {
    screen_width() / 2.0 - GRID_W / 2.0 + 30.0
}

// slots in the same beat sit close together, with a wider gap between beats so the beat lines stay readable
fn cell_rect(division: usize, bar: usize, slot: usize) -> Rect {
    let cols = BEATS_PER_BAR * division;
    let (gap, beat_gap) = if division == 1 { (8.0, 0.0) } else { (3.0, 10.0) };
    let w = (GRID_W - (cols - 1) as f32 * gap - (BEATS_PER_BAR - 1) as f32 * beat_gap) / cols as f32;
    let x = grid_x() + slot as f32 * (w + gap) + (slot / division) as f32 * beat_gap;
    Rect::new(x, 124.0 + bar as f32 * (CELL_H + ROW_GAP), w, CELL_H)
}

fn split_rect(i: usize) -> Rect {
    Rect::new(grid_x() + i as f32 * 96.0, 58.0, 88.0, 28.0)
}

fn brush_rect(i: usize) -> Rect {
    Rect::new(grid_x() + i as f32 * 60.0, 350.0, 52.0, 40.0)
}

fn name_rect() -> Rect {
    Rect::new(grid_x(), 428.0, GRID_W, 36.0)
}

fn action_rect(i: usize) -> Rect {
    Rect::new(grid_x() + i as f32 * 125.0, 478.0, 110.0, 38.0)
}

// what a brush paints, shown under the brushes for the one under the mouse, or else the one picked
fn brush_hint(b: Option<u8>) -> &'static str {
    match b.map(crate::scheme::kind) {
        Some(crate::scheme::Kind::Rhyme) => "A to D rhyme: the same letter rhymes within a block, different letters never share a vowel",
        Some(crate::scheme::Kind::Alliteration) => "1 and 2 alliterate: the same number starts with the same sound, and the stress is on that first syllable",
        Some(crate::scheme::Kind::Free) => "? is a free word: any common word that rhymes with nothing, work it into the line",
        None => "erase: click a cell to clear it, right click clears with any brush",
    }
}

// brushes are the letters plus an eraser at the end
fn brushes() -> Vec<Option<u8>> {
    LETTERS.iter().map(|&l| Some(l)).chain([None]).collect()
}

fn letters_in(bars: &[Bar]) -> usize {
    bars.iter().flatten().filter(|c| c.is_some()).count()
}

// what a left or right click does to the editor; clicking a cell with its own letter clears it, right click always clears
pub fn editor_click(ed: &Editor, templates: &[Scheme], mouse: Vec2, right: bool) -> (Editor, EditorAction) {
    if ed.menu_open || dropdown_button().contains(mouse) {
        let (menu_open, picked) = dropdown_click(ed.menu_open, ed.template, templates.len(), mouse);
        // picking any item loads it, even the current one, so a template can be reset to after painting over it
        let item_hit = ed.menu_open && (0..templates.len()).any(|i| dropdown_item(i).contains(mouse));
        let (bars, division) = if item_hit { (four_bars(&templates[picked].bars, templates[picked].division), templates[picked].division) } else { (ed.bars.clone(), ed.division) };
        return (Editor { menu_open, template: picked, bars, division, ..ed.clone() }, EditorAction::Nothing);
    }
    let slots = BEATS_PER_BAR * ed.division;
    let hit_cell = (0..4).flat_map(|b| (0..slots).map(move |k| (b, k))).find(|&(b, k)| cell_rect(ed.division, b, k).contains(mouse));
    if let Some((b, k)) = hit_cell {
        let old = ed.bars[b][k];
        let new = if right || old == ed.brush { None } else { ed.brush };
        let bars = ed.bars.iter().enumerate().map(|(i, bar)| bar.iter().enumerate().map(|(j, &c)| if i == b && j == k { new } else { c }).collect()).collect();
        return (Editor { bars, ..ed.clone() }, EditorAction::Nothing);
    }
    if let Some(&division) = DIVISIONS.iter().enumerate().find(|(i, _)| split_rect(*i).contains(mouse)).map(|(_, d)| d) {
        let bars = remap(&ed.bars, ed.division, division);
        let lost = letters_in(&ed.bars) - letters_in(&bars);
        let note = if lost > 0 { format!("{lost} cell{} had no matching slot and were dropped", if lost == 1 { "" } else { "s" }) } else { String::new() };
        return (Editor { bars, division, note, ..ed.clone() }, EditorAction::Nothing);
    }
    if let Some(brush) = brushes().into_iter().enumerate().find(|(i, _)| brush_rect(*i).contains(mouse)).map(|(_, b)| b) {
        return (Editor { brush, ..ed.clone() }, EditorAction::Nothing);
    }
    let action = [EditorAction::Play, EditorAction::Save, EditorAction::Close].into_iter().enumerate().find(|(i, _)| action_rect(*i).contains(mouse)).map(|(_, a)| a);
    (ed.clone(), action.unwrap_or(EditorAction::Nothing))
}

// letters, digits and spaces go into the name, backspace takes one off
pub fn editor_type(ed: &Editor, typed: &[char], backspace: bool) -> Editor {
    let kept: String = typed.iter().filter(|c| c.is_ascii_alphanumeric() || **c == ' ').collect();
    let name: String = format!("{}{}", ed.name, kept).chars().take(24).collect();
    let name = if backspace { name.chars().take(name.chars().count().saturating_sub(1)).collect() } else { name };
    Editor { name, ..ed.clone() }
}

pub fn draw_editor(ed: &Editor, templates: &[Scheme], mouse: Vec2) {
    clear_background(BG);
    draw_text("scheme editor", 24.0, 38.0, 30.0, WHITE);
    draw_text("start from", dropdown_button().x - 96.0, 36.0, 20.0, GRAY);

    draw_text("split", grid_x() - 62.0, 78.0, 20.0, GRAY);
    DIVISIONS.iter().zip(SPLIT_NAMES).enumerate().for_each(|(i, (&d, label))| draw_button(split_rect(i), label, mouse, ed.division == d));

    let slots = BEATS_PER_BAR * ed.division;
    (0..BEATS_PER_BAR).for_each(|k| {
        let (l, r) = (cell_rect(ed.division, 0, k * ed.division), cell_rect(ed.division, 0, (k + 1) * ed.division - 1));
        fitted(&format!("beat {}", k + 1), (l.x + r.x + r.w) / 2.0, 112.0, 18.0, r.x + r.w - l.x, GRAY);
    });
    (0..4).for_each(|b| {
        let r = cell_rect(ed.division, b, 0);
        draw_text(&format!("bar {}", b + 1), grid_x() - 62.0, r.y + 29.0, 20.0, GRAY);
        (0..slots).for_each(|k| {
            let r = cell_rect(ed.division, b, k);
            let on_beat = k % ed.division == 0;
            match ed.bars[b][k] {
                Some(l) => {
                    draw_rectangle(r.x, r.y, r.w, r.h, dim(letter_color(l), 0.25));
                    fitted(&(l as char).to_string(), r.center().x, r.center().y, 30.0, r.w, letter_color(l));
                }
                None => {
                    draw_rectangle(r.x, r.y, r.w, r.h, PANEL);
                    draw_circle(r.center().x, r.center().y, if on_beat { 5.0 } else { 3.0 }, DARKGRAY);
                }
            }
            draw_rectangle_lines(r.x, r.y, r.w, r.h, 1.0, if r.contains(mouse) { WHITE } else { EDGE });
        });
    });

    let hovered = brushes().into_iter().enumerate().find(|(i, _)| brush_rect(*i).contains(mouse)).map_or(ed.brush, |(_, b)| b);
    fitted(brush_hint(hovered), screen_width() / 2.0, 408.0, 18.0, screen_width() - 40.0, GRAY);
    brushes().into_iter().enumerate().for_each(|(i, b)| {
        let r = brush_rect(i);
        draw_button(r, "", mouse, ed.brush == b);
        match b {
            Some(l) => fitted(&(l as char).to_string(), r.center().x, r.center().y, 28.0, r.w, letter_color(l)),
            None => fitted("erase", r.center().x, r.center().y, 20.0, r.w - 8.0, GRAY),
        }
    });

    let n = name_rect();
    draw_rectangle(n.x, n.y, n.w, n.h, PANEL);
    draw_rectangle_lines(n.x, n.y, n.w, n.h, 1.0, EDGE);
    draw_text("name", grid_x() - 62.0, n.y + 24.0, 20.0, GRAY);
    let caret = if (get_time() * 2.0) as u64 % 2 == 0 { "|" } else { "" };
    let (text, color) = if ed.name.is_empty() { (format!("{caret}type a name to save"), DARKGRAY) } else { (format!("{}{caret}", ed.name), WHITE) };
    draw_text(&text, n.x + 10.0, n.y + 24.0, 20.0, color);

    ["play", "save", "close"].iter().enumerate().for_each(|(i, l)| draw_button(action_rect(i), l, mouse, false));
    fitted(&ed.note, screen_width() / 2.0, 540.0, 20.0, screen_width() - 40.0, ORANGE);
    help_line("pick a split and a letter, click cells to paint, click again or right click to clear   play uses it now, save keeps it");
    draw_dropdown(templates, ed.template, ed.menu_open, None, mouse);
}

// toggles for how loose rhymes may be, left of the edit button
pub fn slant_button() -> Rect {
    Rect::new(screen_width() - 480.0, 14.0, 70.0, 32.0)
}

pub fn multi_button() -> Rect {
    Rect::new(screen_width() - 404.0, 14.0, 70.0, 32.0)
}

pub fn mode_click(mode: Mode, mouse: Vec2) -> Mode {
    match (slant_button().contains(mouse), multi_button().contains(mouse)) {
        (true, _) => Mode { slant: !mode.slant, ..mode },
        (_, true) => Mode { multi: !mode.multi, ..mode },
        _ => mode,
    }
}

pub fn mode_hint(mouse: Vec2) -> Option<&'static str> {
    match (slant_button().contains(mouse), multi_button().contains(mouse)) {
        (true, _) => Some("slant rhymes: only the vowels have to match, nation with vacant"),
        (_, true) => Some("multisyllable rhymes: the syllable before the stress rhymes too, location with rotation"),
        _ => None,
    }
}

// the top right controls in the game view: rhyme toggles, edit button and scheme dropdown
pub fn draw_button_bar(schemes: &[Scheme], selected: usize, open: bool, mode: Mode, random: &RandomView, mouse: Vec2) {
    draw_button(slant_button(), "slant", mouse, mode.slant);
    draw_button(multi_button(), "multi", mouse, mode.multi);
    draw_button(edit_button(), "edit", mouse, false);
    draw_dropdown(schemes, selected, open, Some(random), mouse);
}

// the top left controls in the game view: back to the beat menu, and how loud the beat is
pub fn beats_button() -> Rect {
    Rect::new(14.0, 14.0, 70.0, 32.0)
}

pub fn volume_bar() -> Rect {
    Rect::new(150.0, 14.0, 110.0, 32.0)
}

pub fn volume_at(mx: f32) -> f32 {
    let r = volume_bar();
    ((mx - r.x - 8.0) / (r.w - 16.0)).clamp(0.0, 1.0)
}

pub fn draw_top_left(volume: f32, mouse: Vec2) {
    draw_button(beats_button(), "beats", mouse, false);
    let r = volume_bar();
    draw_text("vol", r.x - 54.0 + 12.0, r.y + 21.0, 20.0, GRAY);
    draw_rectangle(r.x, r.y, r.w, r.h, if r.contains(mouse) { HOVER } else { PANEL });
    draw_rectangle_lines(r.x, r.y, r.w, r.h, 1.0, EDGE);
    let (x0, w, y) = (r.x + 8.0, r.w - 16.0, r.y + r.h / 2.0);
    draw_line(x0, y, x0 + w, y, 2.0, EDGE);
    draw_line(x0, y, x0 + w * volume, y, 2.0, ORANGE);
    draw_circle(x0 + w * volume, y, 6.0, WHITE);
}

// the beat menu: the library, a button to add beats, and what the beat tracker is doing
const MENU_W: f32 = 640.0;
const ROW_H: f32 = 36.0;
const ROWS_TOP: f32 = 236.0;

fn menu_x() -> f32 {
    ((screen_width() - MENU_W.min(screen_width() - 32.0)) / 2.0).max(16.0)
}

fn menu_w() -> f32 {
    MENU_W.min(screen_width() - 32.0)
}

pub fn add_button(label: &str) -> Rect {
    Rect::new(menu_x(), 96.0, measure_text(label, None, 20, 1.0).width + 28.0, 32.0)
}

pub fn back_button() -> Rect {
    Rect::new(menu_x() + menu_w() - 80.0, 96.0, 80.0, 32.0)
}

// rows that fit above the credits line
pub fn rows_shown() -> usize {
    (((screen_height() - ROWS_TOP - 56.0) / (ROW_H + 4.0)).floor() as usize).max(1)
}

pub fn beat_row(i: usize) -> Rect {
    Rect::new(menu_x(), ROWS_TOP + i as f32 * (ROW_H + 4.0), menu_w() - ROW_H - 4.0, ROW_H)
}

pub fn remove_button(i: usize) -> Rect {
    let r = beat_row(i);
    Rect::new(r.x + r.w + 4.0, r.y, ROW_H, ROW_H)
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum MenuAction {
    Open(usize),
    Remove(usize),
    Add,
    Back,
    Nothing,
}

// rows are numbered from the top of the list, first is how far it is scrolled
pub fn menu_click(count: usize, first: usize, add_label: &str, can_go_back: bool, mouse: Vec2) -> MenuAction {
    let shown = (first..count).take(rows_shown()).enumerate();
    if add_button(add_label).contains(mouse) {
        MenuAction::Add
    } else if can_go_back && back_button().contains(mouse) {
        MenuAction::Back
    } else {
        shown
            .clone()
            .find(|&(slot, _)| remove_button(slot).contains(mouse))
            .map(|(_, i)| MenuAction::Remove(i))
            .or_else(|| shown.clone().find(|&(slot, _)| beat_row(slot).contains(mouse)).map(|(_, i)| MenuAction::Open(i)))
            .unwrap_or(MenuAction::Nothing)
    }
}

// greedy word wrap to a width at a font size
fn wrap(text: &str, size: u16, max_w: f32) -> Vec<String> {
    text.split_whitespace().fold(Vec::<String>::new(), |mut lines, word| {
        match lines.last_mut() {
            Some(l) if measure_text(&format!("{l} {word}"), None, size, 1.0).width <= max_w => {
                l.push(' ');
                l.push_str(word);
            }
            _ => lines.push(word.to_string()),
        }
        lines
    })
}

pub struct MenuView<'a> {
    pub names: &'a [(String, Option<f64>)],
    pub first: usize,
    pub current: Option<usize>,
    pub status: &'a str,
    pub progress: Option<f32>,
    pub failed: bool,
    pub add_label: &'a str,
    pub add_hint: &'a str,
    pub can_go_back: bool,
}

pub fn draw_menu(v: &MenuView, mouse: Vec2) {
    clear_background(BG);
    let (x, w) = (menu_x(), menu_w());
    draw_text("rhyme game", x, 50.0, 32.0, WHITE);
    fitted(v.add_hint, x + w / 2.0, 78.0, 18.0, w, DARKGRAY);
    draw_button(add_button(v.add_label), v.add_label, mouse, false);
    if v.can_go_back {
        draw_button(back_button(), "back", mouse, false);
    }
    let lines = wrap(v.status, 18, w);
    lines.iter().take(3).enumerate().for_each(|(i, l)| {
        draw_text(l, x, 156.0 + i as f32 * 20.0, 18.0, if v.failed { Color::new(1.0, 0.42, 0.42, 1.0) } else { GRAY });
    });
    if let Some(p) = v.progress {
        draw_rectangle(x, 214.0, w, 6.0, PANEL);
        draw_rectangle(x, 214.0, w * p.clamp(0.0, 1.0), 6.0, ORANGE);
    }
    if v.names.is_empty() {
        draw_text("no beats yet", x, ROWS_TOP + 24.0, 20.0, DARKGRAY);
    }
    (v.first..v.names.len()).take(rows_shown()).enumerate().for_each(|(slot, i)| {
        let r = beat_row(slot);
        let (name, duration) = &v.names[i];
        draw_rectangle(r.x, r.y, r.w, r.h, if r.contains(mouse) { HOVER } else { PANEL });
        if v.current == Some(i) {
            draw_rectangle(r.x, r.y, 3.0, r.h, ORANGE)
        }
        let length = duration.map(clock).unwrap_or_else(|| String::from("new"));
        let lw = measure_text(&length, None, 18, 1.0).width;
        draw_text(&length, r.x + r.w - lw - 12.0, r.y + 24.0, 18.0, DARKGRAY);
        fitted(name, r.x + (r.w - lw - 24.0) / 2.0, r.y + r.h / 2.0, 20.0, r.w - lw - 36.0, WHITE);
        draw_button(remove_button(slot), "x", mouse, false);
    });
    if v.names.len() > rows_shown() {
        fitted(&format!("{}-{} of {}, scroll for more", v.first + 1, (v.first + rows_shown()).min(v.names.len()), v.names.len()), x + w / 2.0, screen_height() - 50.0, 16.0, w, DARKGRAY);
    }
    help_line("beat tracking by Beat This! (JKU Linz), rhymes from the CMU Pronouncing Dictionary and wordfreq");
}
