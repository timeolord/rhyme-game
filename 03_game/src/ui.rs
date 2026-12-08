// everything drawn on screen: the scrolling bars, the seek bar, the scheme dropdown and the scheme editor
use crate::grid::{BEATS_PER_BAR, Grid, index_at, local_bpm, nearest_index, start_bar};
use crate::scheme::{Bar, Group, Scheme, word_for_cell};
use macroquad::prelude::*;

// how long rows take to glide up one slot when a new bar starts
const SCROLL_SECONDS: f64 = 0.25;
// upcoming bars shown below the playing one
const ROWS_AHEAD: usize = 3;
// the letters the editor offers
pub const LETTERS: [u8; 4] = [b'A', b'B', b'C', b'D'];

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

// the hint line along the bottom edge, shrunk to fit narrow windows
fn help_line(text: &str) {
    fitted(text, screen_width() / 2.0, screen_height() - 24.0, 16.0, screen_width() - 24.0, DARKGRAY);
}

// text centered on a point, shrunk if needed so it fits the given width
fn fitted(text: &str, cx: f32, cy: f32, size: f32, max_w: f32, color: Color) {
    let w = measure_text(text, None, size as u16, 1.0).width;
    let size = if w > max_w { size * max_w / w } else { size };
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

// one beat dot: the playing beat is big, beats already played in this bar stay filled, the 1 is orange
fn draw_dot(x: f32, y: f32, k: usize, now: bool, in_bar: Option<usize>, alpha: f32) {
    let playing = now && in_bar == Some(k);
    let played = now && in_bar.is_some_and(|i| i > k);
    let base = if k == 0 { ORANGE } else { WHITE };
    let color = match (playing, played) {
        (true, _) => base,
        (_, true) => dim(base, 0.5),
        _ => dim(DARKGRAY, alpha),
    };
    draw_circle(x, y, if playing { 16.0 } else { 10.0 }, color);
}

// a row is one bar split into a column per beat: a rhyme word where the scheme has a letter, a beat dot where it doesn't;
// intro bars are all dots
#[allow(clippy::too_many_arguments)]
fn draw_row(groups: &[Group], seed: u64, scheme: &Scheme, word_bar: Option<usize>, y: f32, alpha: f32, now: bool, in_bar: Option<usize>) {
    let col_w = (screen_width() - 80.0) / BEATS_PER_BAR as f32;
    let cx = |k: usize| 40.0 + col_w * (k as f32 + 0.5);
    (0..BEATS_PER_BAR).for_each(|k| {
        let cell = word_bar.and_then(|b| scheme.bars[b % scheme.bars.len()][k].zip(word_for_cell(groups, seed, scheme, b, k)));
        match cell {
            Some((letter, word)) => {
                let landing = now && in_bar == Some(k);
                let color = if landing { WHITE } else { dim(letter_color(letter), alpha) };
                fitted(word, cx(k), y, if landing { 52.0 } else { 42.0 }, col_w - 12.0, color);
            }
            None => draw_dot(cx(k), y, k, now, in_bar, alpha),
        }
    });
}

pub fn draw_frame(g: &Grid, groups: &[Group], seed: u64, scheme: &Scheme, pos: f64, status: &str) {
    clear_background(BG);
    let h = screen_height();
    let bar = index_at(&g.downbeats, pos);
    // beats since the 1, long bars just keep the last dot lit
    let in_bar = bar.and_then(|b| index_at(&g.beats, pos).map(|i| i.saturating_sub(nearest_index(&g.beats, g.downbeats[b])).min(BEATS_PER_BAR - 1)));
    let first = start_bar(g);
    let n = bar.unwrap_or(0);

    // eased glide right after each 1: rows start one slot low and settle into place
    let since = bar.map_or(SCROLL_SECONDS, |b| pos - g.downbeats[b]);
    let p = (since / SCROLL_SECONDS).clamp(0.0, 1.0) as f32;
    let lag = (1.0 - p).powi(3);
    let (y_now, spacing) = (h * 0.3, h * 0.12);

    (n.saturating_sub(2)..=n + ROWS_AHEAD + 1).filter(|&k| k < g.downbeats.len().max(1)).for_each(|k| {
        let slot = k as f32 - n as f32 + lag;
        let alpha = slot_alpha(slot);
        if alpha > 0.0 {
            let word_bar = (k >= first).then(|| k - first);
            draw_row(groups, seed, scheme, word_bar, (y_now + slot * spacing).round(), alpha, bar == Some(k), in_bar);
        }
    });

    if n < first || bar.is_none() {
        let left = first - n;
        centered(&format!("intro, words in {} bar{}", left, if left == 1 { "" } else { "s" }), y_now + (ROWS_AHEAD as f32 + 1.0) * spacing, 28.0, GRAY);
    }

    let name = if scheme.name.is_empty() { "unnamed" } else { &scheme.name };
    centered(&format!("{:.1} bpm   {}   {}", local_bpm(g, pos), name, status), h - 50.0, 22.0, GRAY);
    help_line("space pause  t tap  left/right the 1  up/down start  [ ] half/double  s scheme  e edit  n words  r restart  g grid");
}

// the seek bar spans the window minus room for the time labels on each side
pub struct SeekBar {
    pub x: f32,
    pub y: f32,
    pub w: f32,
}

pub fn seek_bar() -> SeekBar {
    SeekBar { x: 80.0, y: screen_height() - 90.0, w: screen_width() - 160.0 }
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
        bar.iter().enumerate().for_each(|(k, c)| {
            draw_rectangle(x + k as f32 * 7.0, y + r as f32 * 7.0, 6.0, 6.0, c.map_or(Color::from_rgba(55, 55, 66, 255), letter_color));
        });
    });
}

fn draw_scheme_label(s: &Scheme, r: Rect) {
    draw_mini(&s.bars, r.x + 10.0, r.y + 3.0);
    draw_text(if s.name.is_empty() { "unnamed" } else { &s.name }, r.x + 48.0, r.y + 21.0, 20.0, GRAY);
}

pub fn draw_dropdown(schemes: &[Scheme], selected: usize, open: bool, mouse: Vec2) {
    let b = dropdown_button();
    draw_rectangle(b.x, b.y, b.w, b.h, if b.contains(mouse) || open { HOVER } else { PANEL });
    draw_rectangle_lines(b.x, b.y, b.w, b.h, 1.0, EDGE);
    draw_scheme_label(&schemes[selected], b);
    draw_text(if open { "^" } else { "v" }, b.x + b.w - 20.0, b.y + 21.0, 20.0, GRAY);
    if open {
        schemes.iter().enumerate().for_each(|(i, s)| {
            let r = dropdown_item(i);
            draw_rectangle(r.x, r.y, r.w, r.h, if r.contains(mouse) { HOVER } else { PANEL });
            if i == selected {
                draw_rectangle(r.x, r.y, 3.0, r.h, ORANGE)
            }
            draw_scheme_label(s, r);
        });
        let last = dropdown_item(schemes.len() - 1);
        draw_rectangle_lines(b.x, b.y, b.w, last.y + last.h - b.y, 1.0, EDGE);
    }
}

// the scheme editor: a 4 by 4 grid painted with a letter brush, a name, and templates to start from
#[derive(Clone)]
pub struct Editor {
    pub bars: Vec<Bar>,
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
    Editor { bars: four_bars(&schemes[current].bars), brush: Some(b'A'), name: String::new(), template: current, menu_open: false, note: String::new() }
}

// the editor always works on exactly 4 bars, padding or cutting whatever it starts from
fn four_bars(bars: &[Bar]) -> Vec<Bar> {
    (0..4).map(|i| bars.get(i).copied().unwrap_or([None; BEATS_PER_BAR])).collect()
}

const CELL_W: f32 = 84.0;
const CELL_H: f32 = 50.0;
const GAP: f32 = 8.0;

fn grid_x() -> f32 {
    screen_width() / 2.0 - 2.0 * (CELL_W + GAP) + 30.0
}

fn grid_w() -> f32 {
    4.0 * (CELL_W + GAP) - GAP
}

fn cell_rect(bar: usize, beat: usize) -> Rect {
    Rect::new(grid_x() + beat as f32 * (CELL_W + GAP), 110.0 + bar as f32 * (CELL_H + GAP), CELL_W, CELL_H)
}

fn brush_rect(i: usize) -> Rect {
    Rect::new(grid_x() + i as f32 * 74.0, 354.0, 64.0, 40.0)
}

fn name_rect() -> Rect {
    Rect::new(grid_x(), 414.0, grid_w(), 36.0)
}

fn action_rect(i: usize) -> Rect {
    Rect::new(grid_x() + i as f32 * 125.0, 470.0, 110.0, 38.0)
}

// brushes are the letters plus an eraser at the end
fn brushes() -> Vec<Option<u8>> {
    LETTERS.iter().map(|&l| Some(l)).chain([None]).collect()
}

// what a left or right click does to the editor; clicking a cell with its own letter clears it, right click always clears
pub fn editor_click(ed: &Editor, templates: &[Scheme], mouse: Vec2, right: bool) -> (Editor, EditorAction) {
    if ed.menu_open || dropdown_button().contains(mouse) {
        let (menu_open, picked) = dropdown_click(ed.menu_open, ed.template, templates.len(), mouse);
        // picking any item loads it, even the current one, so a template can be reset to after painting over it
        let item_hit = ed.menu_open && (0..templates.len()).any(|i| dropdown_item(i).contains(mouse));
        let loaded = if item_hit { four_bars(&templates[picked].bars) } else { ed.bars.clone() };
        return (Editor { menu_open, template: picked, bars: loaded, ..ed.clone() }, EditorAction::Nothing);
    }
    let hit_cell = (0..4).flat_map(|b| (0..BEATS_PER_BAR).map(move |k| (b, k))).find(|&(b, k)| cell_rect(b, k).contains(mouse));
    if let Some((b, k)) = hit_cell {
        let old = ed.bars[b][k];
        let new = if right || old == ed.brush { None } else { ed.brush };
        let bars = ed.bars.iter().enumerate().map(|(i, bar)| if i == b { std::array::from_fn(|j| if j == k { new } else { bar[j] }) } else { *bar }).collect();
        return (Editor { bars, ..ed.clone() }, EditorAction::Nothing);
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

    (0..BEATS_PER_BAR).for_each(|k| fitted(&format!("beat {}", k + 1), cell_rect(0, k).center().x, 94.0, 18.0, CELL_W, GRAY));
    (0..4).for_each(|b| {
        let r = cell_rect(b, 0);
        draw_text(&format!("bar {}", b + 1), r.x - 62.0, r.y + 31.0, 20.0, GRAY);
        (0..BEATS_PER_BAR).for_each(|k| {
            let r = cell_rect(b, k);
            match ed.bars[b][k] {
                Some(l) => {
                    draw_rectangle(r.x, r.y, r.w, r.h, dim(letter_color(l), 0.25));
                    fitted(&(l as char).to_string(), r.center().x, r.center().y, 32.0, r.w, letter_color(l));
                }
                None => {
                    draw_rectangle(r.x, r.y, r.w, r.h, PANEL);
                    draw_circle(r.center().x, r.center().y, 5.0, DARKGRAY);
                }
            }
            draw_rectangle_lines(r.x, r.y, r.w, r.h, 1.0, if r.contains(mouse) { WHITE } else { EDGE });
        });
    });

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
    draw_text("name", n.x - 62.0, n.y + 24.0, 20.0, GRAY);
    let caret = if (get_time() * 2.0) as u64 % 2 == 0 { "|" } else { "" };
    let (text, color) = if ed.name.is_empty() { (format!("{caret}type a name to save"), DARKGRAY) } else { (format!("{}{caret}", ed.name), WHITE) };
    draw_text(&text, n.x + 10.0, n.y + 24.0, 20.0, color);

    ["play", "save", "close"].iter().enumerate().for_each(|(i, l)| draw_button(action_rect(i), l, mouse, false));
    fitted(&ed.note, screen_width() / 2.0, 535.0, 20.0, screen_width() - 40.0, ORANGE);
    help_line("pick a letter and click cells to paint, click again or right click to clear   play uses it now, save keeps it   esc closes");
    draw_dropdown(templates, ed.template, ed.menu_open, mouse);
}

// the top right controls in the game view: edit button and scheme dropdown
pub fn draw_button_bar(schemes: &[Scheme], selected: usize, open: bool, mouse: Vec2) {
    draw_button(edit_button(), "edit", mouse, false);
    draw_dropdown(schemes, selected, open, mouse);
}
