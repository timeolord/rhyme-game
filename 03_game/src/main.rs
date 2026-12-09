// freestyle over your own beat: bars scroll past, each with rhyme words on the beats its scheme marks
// desktop: run from the workspace root, cargo run --release --manifest-path 03_game/Cargo.toml -- <beat name>
// browser: built for wasm32 by 04_web/build_game.fish, the page hands it beats (see 04_web/site)
mod grid;
mod platform;
mod scheme;
mod ui;

use grid::*;
use macroquad::prelude::*;
use platform::*;
use scheme::*;
use ui::*;

const TAP_TIMEOUT: f64 = 2.0;

// bars from where the words start to the end of the song
fn word_bars(g: &Grid) -> usize {
    g.downbeats.len().saturating_sub(start_bar(g))
}

fn plan_for<'a>(groups: &'a [Group], seed: u64, scheme: &Scheme, g: &Grid) -> Plan<'a> {
    plan_words(groups, seed, scheme, word_bars(g))
}

async fn load_text(path: &str) -> String {
    macroquad::file::load_string(path).await.unwrap_or_else(|e| panic!("{path}: {e}"))
}

// everything that belongs to one beat, rebuilt whenever a new beat arrives
struct Session {
    duration: f64,
    auto: Grid,
    grid: Grid,
    player: Player,
    taps: Vec<f64>,
    // each tap session starts from a snapshot, and earlier tapped regions are fenced off by their start times
    tap_base: Grid,
    anchors: Vec<f64>,
    anchors_base: Vec<f64>,
    // while dragging, the knob position is a preview and the actual seek happens on release
    drag: Option<f64>,
    // the smoothed song time the screen follows
    song_time: f64,
}

fn new_session(a: &Analysis, player: Player) -> Session {
    let grid = grid_from_analysis(a);
    Session { duration: a.duration, auto: grid.clone(), tap_base: grid.clone(), grid, song_time: player.position(), player, taps: Vec::new(), anchors: Vec::new(), anchors_base: Vec::new(), drag: None }
}

fn draw_waiting() {
    clear_background(Color::from_rgba(18, 18, 24, 255));
    let text = "pick a beat to start";
    let d = measure_text(text, None, 32, 1.0);
    draw_text(text, (screen_width() - d.width) / 2.0, screen_height() / 2.0, 32.0, GRAY);
}

#[cfg(not(target_arch = "wasm32"))]
async fn snapshots(args: &[String], analysis: &Analysis, groups: &[Group], schemes: &[Scheme]) {
    let out = args.get(3).expect("--snap needs an output dir");
        let grid = grid_from_analysis(&analysis);
        let times: Vec<f64> = args[4..].iter().map(|t| t.parse::<f64>().expect("snapshot times are seconds")).collect();
        let first = times.first().copied().unwrap_or(0.0);
        let (division, bars) = parse_pattern("A..A..B..A../..C..B..C.../D.D.D.....A./AB.CD.......").unwrap();
        let inner = Scheme { name: String::from("triplets"), division, bars };
        let away = vec2(-1.0, -1.0);
        for t in &times {
            draw_frame(&grid, &plan_for(&groups, 1, &schemes[0], &grid), &schemes[0], *t, "snapshot");
            draw_seek_bar(&seek_bar(), &grid, *t, analysis.duration, false);
            draw_controls(true, false, away);
            draw_button_bar(&schemes, 0, false, away);
            get_screen_data().export_png(&format!("{out}/{t:.2}.png"));
            next_frame().await;
        }
        let shots: [(&str, Box<dyn Fn()>); 3] = [
            ("menu", Box::new(|| {
                draw_frame(&grid, &plan_for(&groups, 1, &schemes[0], &grid), &schemes[0], first, "snapshot");
                draw_seek_bar(&seek_bar(), &grid, first, analysis.duration, false);
                draw_button_bar(&schemes, 0, true, dropdown_item(1).center());
            })),
            ("editor", Box::new(|| {
                let ed = Editor { bars: inner.bars.clone(), division: inner.division, name: String::from("triplets"), ..new_editor(&schemes, 0) };
                draw_editor(&ed, &schemes, vec2(-1.0, -1.0));
            })),
            ("inner", Box::new(|| {
                draw_frame(&grid, &plan_for(&groups, 1, &inner, &grid), &inner, first, "snapshot");
                draw_seek_bar(&seek_bar(), &grid, first, analysis.duration, false);
            })),
        ];
        for (shot, draw) in shots.iter() {
            draw();
            get_screen_data().export_png(&format!("{out}/{shot}.png"));
            next_frame().await;
        }
}

#[macroquad::main("rhyme game")]
async fn main() {
    let groups: Vec<Group> = serde_json::from_str(&load_text(RHYMES_FILE).await).expect("rhymes json");
    let default_schemes = load_text(SCHEMES_FILE).await;
    // the player's own schemes (in a browser) merged over the templates: templates added later still show up, and a
    // saved scheme with a template's name wins. lines identical to a template are dropped, which also cleans up
    // stores from before, when the whole list was saved
    let templates = parse_schemes(&default_schemes);
    let own: Vec<Scheme> = parse_schemes(&stored_schemes().unwrap_or_default()).into_iter().filter(|s| !templates.contains(s)).collect();
    let mut own_text = own.iter().fold(String::new(), |t, s| upsert_line(&t, s));
    let mut schemes_text = own.iter().fold(default_schemes, |t, s| upsert_line(&t, s));
    let mut schemes = parse_schemes(&schemes_text);
    assert!(!schemes.is_empty(), "{SCHEMES_FILE} has no valid schemes");
    warm_fonts();

    #[cfg(not(target_arch = "wasm32"))]
    let mut session = {
        let args: Vec<String> = std::env::args().collect();
        let name = args.get(1).expect("usage: rhyme_game <beat name> [--snap <out dir> <seconds>...], see 01_analyze/output/");
        let analysis: Analysis = serde_json::from_str(&load_text(&format!("01_analyze/output/{name}/analysis.json")).await).expect("analysis json");
        // snapshot mode: draw the frame at each given song time to a png, no audio, fixed words, then exit
        if args.get(2).is_some_and(|a| a == "--snap") {
            snapshots(&args, &analysis, &groups, &schemes).await;
            return;
        }
        Some(new_session(&analysis, open_player(&format!("01_analyze/output/{name}/audio.wav"))))
    };
    #[cfg(target_arch = "wasm32")]
    let mut session: Option<Session> = None;

    let mut seed: u64 = mix(get_time().to_bits());
    // every word of the song, worked out up front so none repeats, and what it was worked out from
    let mut plan: Plan = Plan::empty();
    let mut plan_key: Option<(u64, Scheme, usize)> = None;
    let mut status = String::from("auto grid");
    // start on the scheme picked last time, if it still exists
    let mut scheme: usize = stored_choice().and_then(|n| schemes.iter().position(|s| s.name == n)).unwrap_or(0);
    let mut chosen = schemes[scheme].name.clone();
    let mut menu_open = false;
    // the scheme editor, open while this is some
    let mut editor: Option<Editor> = None;
    let mut last_frame = get_time();

    loop {
        // the page can hand over a new beat at any time; it starts playing it itself
        if let Some((json, player)) = next_beat() {
            match serde_json::from_str::<Analysis>(&json) {
                Ok(a) => {
                    session = Some(new_session(&a, player));
                    plan_key = None;
                    status = String::from("auto grid");
                }
                Err(e) => status = format!("bad beat data: {e}"),
            }
        }
        let Some(s) = session.as_mut() else {
            draw_waiting();
            next_frame().await;
            continue;
        };
        let bar = seek_bar();
        let mouse = mouse_position();
        let now = get_time();
        s.song_time = smooth_clock(s.song_time, s.player.position(), now - last_frame, s.player.playing());
        last_frame = now;

        // while the editor is open it takes every click and key, the beat keeps playing underneath
        if let Some(ed) = editor.take() {
            let typed: Vec<char> = std::iter::from_fn(get_char_pressed).collect();
            let ed = editor_type(&ed, &typed, is_key_pressed(KeyCode::Backspace));
            let left = is_mouse_button_pressed(MouseButton::Left);
            let right = is_mouse_button_pressed(MouseButton::Right);
            let (ed, action) = if left || right { editor_click(&ed, &schemes, mouse.into(), right) } else { (ed, EditorAction::Nothing) };
            match action {
                EditorAction::Nothing => editor = Some(ed),
                EditorAction::Close => {}
                EditorAction::Play => {
                    (schemes, scheme) = upsert(&schemes, Scheme { name: String::from("unsaved"), division: ed.division, bars: ed.bars.clone() });
                    status = String::from("playing unsaved scheme");
                }
                EditorAction::Save if ed.name.trim().is_empty() => editor = Some(Editor { note: String::from("type a name first"), ..ed }),
                EditorAction::Save => {
                    let saved = Scheme { name: ed.name.trim().to_string(), division: ed.division, bars: ed.bars.clone() };
                    let text = upsert_line(&schemes_text, &saved);
                    let own = upsert_line(&own_text, &saved);
                    match store_schemes(&text, &own) {
                        Ok(where_to) => {
                            status = format!("{} {where_to}", saved.name);
                            schemes_text = text;
                            own_text = own;
                            (schemes, scheme) = upsert(&schemes, saved);
                        }
                        Err(e) => editor = Some(Editor { note: format!("could not save: {e}"), ..ed }),
                    }
                }
            }
            match &editor {
                Some(ed) => draw_editor(ed, &schemes, mouse.into()),
                None => draw_frame(&s.grid, &plan, &schemes[scheme], s.song_time, &status),
            }
            next_frame().await;
            continue;
        }

        if is_mouse_button_pressed(MouseButton::Left) && edit_button().contains(mouse.into()) {
            // drop anything typed before, so it doesn't land in the name
            std::iter::from_fn(get_char_pressed).for_each(drop);
            editor = Some(new_editor(&schemes, scheme));
            menu_open = false;
            next_frame().await;
            continue;
        }
        // the dropdown gets clicks first, so a click on the open list never reaches the seek bar
        let menu_click = is_mouse_button_pressed(MouseButton::Left) && (menu_open || dropdown_button().contains(mouse.into()));
        if menu_click {
            (menu_open, scheme) = dropdown_click(menu_open, scheme, schemes.len(), mouse.into());
        }
        if !menu_click && is_mouse_button_pressed(MouseButton::Left) && on_seek_bar(&bar, mouse) || s.drag.is_some() && is_mouse_button_down(MouseButton::Left) {
            s.drag = Some(seek_time(&bar, mouse.0, s.duration));
        }
        if let Some(t) = s.drag.filter(|_| is_mouse_button_released(MouseButton::Left)) {
            s.player.seek(t);
            s.taps.clear();
            s.drag = None;
        }
        let pos = s.drag.unwrap_or(s.song_time);
        // the button row; an open dropdown keeps the click for itself
        let pressed = (is_mouse_button_pressed(MouseButton::Left) && !menu_click).then(|| control_at(mouse.into())).flatten();
        match pressed {
            Some(Control::PlayPause) => {
                if s.player.playing() { s.player.pause() } else { s.player.resume() }
            }
            Some(Control::Restart) => {
                s.player.seek(0.0);
                s.player.resume();
                s.taps.clear();
            }
            Some(Control::Tap) => {
                if s.taps.last().is_some_and(|&l| (pos - l).abs() > TAP_TIMEOUT) { s.taps.clear() }
                if s.taps.is_empty() {
                    s.tap_base = s.grid.clone();
                    s.anchors_base = s.anchors.clone();
                }
                s.taps.push(pos);
                if s.taps.len() >= 4 {
                    let until = s.anchors_base.iter().copied().filter(|&a| a > s.taps[0] + 0.1).fold(s.duration, f64::min);
                    s.grid = apply_taps(&s.tap_base, &s.taps, until);
                    s.anchors = [s.anchors_base.clone(), vec![fit_taps(&s.taps).0]].concat();
                    status = format!("tapped {}-{} ({} taps)", clock(s.taps[0]), clock(until), s.taps.len());
                } else {
                    status = format!("tapping {}/4", s.taps.len());
                }
            }
            Some(Control::OneEarlier) => s.grid = shift_phase(&s.grid, -1),
            Some(Control::OneLater) => s.grid = shift_phase(&s.grid, 1),
            Some(Control::StartEarlier) => s.grid = shift_start(&s.grid, -1),
            Some(Control::StartLater) => s.grid = shift_start(&s.grid, 1),
            Some(Control::Half) => s.grid = half_time(&s.grid),
            Some(Control::Double) => s.grid = double_time(&s.grid),
            Some(Control::NewWords) => seed = mix(seed),
            Some(Control::AutoGrid) => {
                s.grid = s.auto.clone();
                s.taps.clear();
                s.anchors.clear();
                status = String::from("auto grid");
            }
            None => {}
        }
        // a run of taps ends once the beat has moved on past the timeout
        let tapping = s.taps.last().is_some_and(|&l| (pos - l).abs() <= TAP_TIMEOUT);
        // remember the scheme whenever the pick changes, by name so it survives the list changing
        if schemes[scheme].name != chosen {
            chosen = schemes[scheme].name.clone();
            store_choice(&chosen);
        }
        // replan only when something the plan depends on changed: new words, another scheme, or a moved start
        let key = (seed, schemes[scheme].clone(), word_bars(&s.grid));
        if plan_key.as_ref() != Some(&key) {
            plan = plan_for(&groups, seed, &schemes[scheme], &s.grid);
            plan_key = Some(key);
        }
        // hovering a button explains it in the status line
        let hint = (!menu_open).then(|| control_at(mouse.into())).flatten().map(control_hint);
        draw_frame(&s.grid, &plan, &schemes[scheme], pos, hint.unwrap_or(&status));
        draw_seek_bar(&bar, &s.grid, pos, s.duration, s.drag.is_some());
        draw_controls(s.player.playing(), tapping, mouse.into());
        draw_button_bar(&schemes, scheme, menu_open, mouse.into());
        next_frame().await
    }
}
