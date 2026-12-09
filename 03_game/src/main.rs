// freestyle over your own beat: bars scroll past, each with rhyme words on the beats its scheme marks
// desktop: run from the workspace root, cargo run --release --manifest-path 03_game/Cargo.toml -- [beat name] [--cpu]
// browser: built for wasm32 by 04_web/build_site.fish, the page keeps the beats and runs the tracker (see 04_web/site)
// both pick, add and analyze beats through the same menu, see platform.rs for the little that differs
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
// what the last pick is stored as when it was random; scheme names can't start with *
const RANDOM_CHOICE: &str = "*random";

// bars from where the words start to the end of the song
fn word_bars(g: &Grid) -> usize {
    g.downbeats.len().saturating_sub(start_bar(g))
}

fn plan_for<'a>(words: &'a [Word], pools: &Pools, seed: u64, schemes: &[&Scheme], g: &Grid) -> Plan<'a> {
    plan_words(words, pools, seed, schemes, word_bars(g))
}

// the scheme the playing bar comes from, marked when random picked it
fn playing_name(plan: &Plan, blocks: &[Scheme], random: bool, g: &Grid, pos: f64) -> String {
    let bar = index_at(&g.downbeats, pos).map_or(-1, |b| b as isize - start_bar(g) as isize);
    let name = blocks.get(plan.block_of(bar)).map_or("", |s| s.name.as_str());
    if random { format!("random: {name}") } else { name.to_string() }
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

#[cfg(not(target_arch = "wasm32"))]
async fn snapshots(args: &[String], analysis: &Analysis, words: &[Word], groups: &Pools<'_>, schemes: &[Scheme]) {
    let out = args.get(3).expect("--snap needs an output dir");
        let grid = grid_from_analysis(&analysis);
        let times: Vec<f64> = args[4..].iter().map(|t| t.parse::<f64>().expect("snapshot times are seconds")).collect();
        let first = times.first().copied().unwrap_or(0.0);
        let (division, bars) = parse_pattern("A..1..B..A../..C..B..?.../1.D.D.....A./AB.CD...2..2").unwrap();
        let inner = Scheme { name: String::from("triplets"), division, bars };
        let away = vec2(-1.0, -1.0);
        for t in &times {
            draw_frame(&grid, &plan_for(words, groups, 1, &[&schemes[0]], &grid), &schemes[0].name, *t, "snapshot");
            draw_seek_bar(&seek_bar(), &grid, *t, analysis.duration, false);
            draw_controls(true, false, away);
            draw_button_bar(&schemes, 0, false, PERFECT, &RandomView { picked: &[], on: false }, away);
            draw_top_left(0.8, away);
            get_screen_data().export_png(&format!("{out}/{t:.2}.png"));
            next_frame().await;
        }
        let all_names: Vec<String> = schemes.iter().map(|s| s.name.clone()).collect();
        let shots: [(&str, Box<dyn Fn()>); 4] = [
            ("menu", Box::new(|| {
                draw_frame(&grid, &plan_for(words, groups, 1, &[&schemes[0]], &grid), &schemes[0].name, first, "snapshot");
                draw_seek_bar(&seek_bar(), &grid, first, analysis.duration, false);
                draw_button_bar(&schemes, 0, true, PERFECT, &RandomView { picked: &[], on: false }, dropdown_item(1).center());
            })),
            ("editor", Box::new(|| {
                let ed = Editor { bars: inner.bars.clone(), division: inner.division, name: String::from("triplets"), ..new_editor(&schemes, 0) };
                draw_editor(&ed, &schemes, vec2(-1.0, -1.0));
            })),
            ("random", Box::new(|| {
                let blocks = random_blocks(schemes, &all_names, 1, 40);
                let plan = plan_for(words, groups, 1, &blocks, &grid);
                let owned: Vec<Scheme> = blocks.into_iter().cloned().collect();
                draw_frame(&grid, &plan, &playing_name(&plan, &owned, true, &grid, first), first, "snapshot");
                draw_button_bar(schemes, 0, true, PERFECT, &RandomView { picked: &all_names[..5], on: true }, dropdown_item(3).center());
            })),
            ("inner", Box::new(|| {
                draw_frame(&grid, &plan_for(words, groups, 1, &[&inner], &grid), &inner.name, first, "snapshot");
                draw_seek_bar(&seek_bar(), &grid, first, analysis.duration, false);
            })),
        ];
        for (shot, draw) in shots.iter() {
            draw();
            get_screen_data().export_png(&format!("{out}/{shot}.png"));
            next_frame().await;
        }
}

// drawn at the screen's real pixel density on both builds; without it the browser stretches a css pixel sized canvas
// on high dpi screens and everything goes blurry. layout stays in logical pixels either way
fn window_conf() -> Conf {
    Conf { window_title: String::from("rhyme game"), high_dpi: true, ..Default::default() }
}

#[macroquad::main(window_conf)]
async fn main() {
    let words: Vec<Word> = serde_json::from_str(&load_text(RHYMES_FILE).await).expect("rhymes json");
    let all_groups = rhyme_tiers(&words);
    let (onsets, free) = (onset_groups(&words), [free_group(&words)]);
    let pools = |mode: Mode| Pools { rhymes: tiers_for(&all_groups, mode), onsets: &onsets, free: &free };
    let default_schemes = load_text(SCHEMES_FILE).await;
    // the player's own schemes (in a browser) merged over the templates: templates added later still show up, and a
    // saved scheme with a template's name wins. lines identical to a template are dropped, which also cleans up
    // stores from before, when the whole list was saved
    let templates = parse_schemes(&default_schemes);
    let own: Vec<Scheme> = parse_schemes(&stored(SCHEMES_KEY).unwrap_or_default()).into_iter().filter(|s| !templates.contains(s)).collect();
    let mut own_text = own.iter().fold(String::new(), |t, s| upsert_line(&t, s));
    let mut schemes_text = own.iter().fold(default_schemes, |t, s| upsert_line(&t, s));
    let mut schemes = parse_schemes(&schemes_text);
    assert!(!schemes.is_empty(), "{SCHEMES_FILE} has no valid schemes");
    warm_fonts();

    // a beat named on the command line opens as soon as the library is known
    #[cfg(not(target_arch = "wasm32"))]
    let mut pending: Option<String> = {
        let args: Vec<String> = std::env::args().collect();
        // snapshot mode: draw the frame at each given song time to a png, no audio, fixed words, then exit
        if args.get(2).is_some_and(|a| a == "--snap") {
            let analysis: Analysis = serde_json::from_str(&load_text(&format!("01_analyze/output/{}/analysis.json", args[1])).await).expect("analysis json");
            snapshots(&args, &analysis, &words, &pools(PERFECT), &schemes).await;
            return;
        }
        args.get(1).filter(|a| !a.starts_with("--")).cloned()
    };
    #[cfg(target_arch = "wasm32")]
    let mut pending: Option<String> = None;
    let mut beats = Beats::start();
    let mut session: Option<Session> = None;
    let mut library: Vec<Entry> = Vec::new();
    let mut current: Option<String> = None;
    let mut menu = true;
    let mut menu_first: usize = 0;
    let (mut menu_status, mut menu_progress, mut menu_failed) = (String::from("starting"), None::<f32>, false);
    let mut volume: f32 = stored(VOLUME_KEY).and_then(|v| v.trim().parse().ok()).unwrap_or(0.8);
    let mut volume_drag = false;
    // how loose rhymes may be, kept as the words "slant" and "multi" when on
    let mut mode: Mode = stored(MODE_KEY).map_or(PERFECT, |m| Mode { slant: m.contains("slant"), multi: m.contains("multi") });

    let mut seed: u64 = mix(get_time().to_bits());
    // every word of the song, worked out up front so none repeats, and what it was worked out from
    let mut plan: Plan = Plan::empty();
    let mut plan_key: Option<(u64, Vec<Scheme>, usize, Mode)> = None;
    let mut status = String::from("auto grid");
    // start on the scheme picked last time, if it still exists
    let mut scheme: usize = stored(CHOICE_KEY).and_then(|n| schemes.iter().position(|s| s.name == n.trim())).unwrap_or(0);
    // random plays a different ticked scheme every block; the ticks are kept by name, all templates when never set
    let mut random = stored(CHOICE_KEY).is_some_and(|n| n.trim() == RANDOM_CHOICE);
    let mut picked: Vec<String> = stored(RANDOM_KEY).map_or_else(|| templates.iter().map(|s| s.name.clone()).collect(), |t| t.lines().map(str::to_string).filter(|l| !l.is_empty()).collect());
    let mut chosen = if random { String::from(RANDOM_CHOICE) } else { schemes[scheme].name.clone() };
    let mut menu_open = false;
    // the scheme editor, open while this is some
    let mut editor: Option<Editor> = None;
    let mut last_frame = get_time();

    loop {
        // the library and the beat tracker report back whenever they get somewhere
        for event in beats.events() {
            match event {
                Event::Library(list) => {
                    library = list;
                    if let Some(id) = pending.take().and_then(|name| library.iter().find(|e| e.name == name).map(|e| e.id.clone())) {
                        beats.open(&id);
                        current = Some(id);
                    }
                }
                Event::Status(text, progress) => (menu_status, menu_progress, menu_failed) = (text, progress, false),
                Event::Failed(text) => (menu_status, menu_progress, menu_failed, menu) = (text, None, true, true),
                Event::Ready(id, json, mut player) => match serde_json::from_str::<Analysis>(&json) {
                    Ok(a) => {
                        current = Some(id);
                        player.set_volume(volume);
                        session = Some(new_session(&a, player));
                        plan_key = None;
                        let problems = grid_problems(&a);
                        status = if problems.is_empty() { String::from("auto grid") } else { format!("check the grid, {}, fix it with tap", problems.join(", ")) };
                        (menu, menu_progress) = (false, None);
                        menu_status = format!("playing {}", library.iter().find(|e| Some(&e.id) == current.as_ref()).map_or("", |e| e.name.as_str()));
                    }
                    Err(e) => (menu_status, menu_failed, menu) = (format!("bad grid: {e}"), true, true),
                },
            }
        }
        // a file dropped on the window joins the library and opens, on both builds
        for file in get_dropped_files() {
            let name = file.path.as_ref().and_then(|p| p.file_name()).map_or(String::from("dropped beat"), |n| n.to_string_lossy().into_owned());
            match file.bytes.or_else(|| file.path.as_ref().and_then(|p| std::fs::read(p).ok())) {
                Some(bytes) => {
                    beats.add_file(&name, bytes);
                    (menu, menu_status, menu_failed) = (true, format!("adding {name}"), false);
                }
                None => (menu_status, menu_failed) = (format!("could not read {name}"), true),
            }
        }
        let mouse = mouse_position();
        if menu || session.is_none() {
            menu_first = (menu_first as isize - mouse_wheel().1.signum() as isize).clamp(0, library.len().saturating_sub(rows_shown()) as isize) as usize;
            if is_mouse_button_pressed(MouseButton::Left) {
                match menu_click(library.len(), menu_first, ADD_LABEL, session.is_some(), mouse.into()) {
                    MenuAction::Open(i) => {
                        beats.open(&library[i].id);
                        current = Some(library[i].id.clone());
                        (menu_status, menu_progress, menu_failed) = (format!("opening {}", library[i].name), None, false);
                    }
                    MenuAction::Remove(i) => beats.remove(&library[i].id),
                    MenuAction::Add => beats.add(),
                    MenuAction::Back => menu = false,
                    MenuAction::Nothing => {}
                }
            }
            let names: Vec<(String, Option<f64>)> = library.iter().map(|e| (e.name.clone(), e.duration)).collect();
            let at = current.as_ref().and_then(|id| library.iter().position(|e| &e.id == id));
            draw_menu(
                &MenuView { names: &names, first: menu_first, current: at, status: &menu_status, progress: menu_progress, failed: menu_failed, add_label: ADD_LABEL, add_hint: ADD_HINT, can_go_back: session.is_some() },
                mouse.into(),
            );
            next_frame().await;
            continue;
        }
        let Some(s) = session.as_mut() else { continue };
        let bar = seek_bar();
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
                    random = false;
                    status = String::from("playing unsaved scheme");
                }
                EditorAction::Save if ed.name.trim().is_empty() => editor = Some(Editor { note: String::from("type a name first"), ..ed }),
                EditorAction::Save => {
                    let saved = Scheme { name: ed.name.trim().to_string(), division: ed.division, bars: ed.bars.clone() };
                    let text = upsert_line(&schemes_text, &saved);
                    let own = upsert_line(&own_text, &saved);
                    match store(SCHEMES_KEY, &own) {
                        Ok(where_to) => {
                            status = format!("{} {where_to}", saved.name);
                            schemes_text = text;
                            own_text = own;
                            (schemes, scheme) = upsert(&schemes, saved);
                            random = false;
                        }
                        Err(e) => editor = Some(Editor { note: format!("could not save: {e}"), ..ed }),
                    }
                }
            }
            match &editor {
                Some(ed) => draw_editor(ed, &schemes, mouse.into()),
                None => draw_frame(&s.grid, &plan, &playing_name(&plan, plan_key.as_ref().map_or(&[], |k| &k.1), random, &s.grid, s.song_time), s.song_time, &status),
            }
            next_frame().await;
            continue;
        }

        // the top left: back to the beats, and the volume, which is kept once the drag ends
        if is_mouse_button_pressed(MouseButton::Left) && beats_button().contains(mouse.into()) {
            menu = true;
            next_frame().await;
            continue;
        }
        volume_drag = volume_drag && is_mouse_button_down(MouseButton::Left) || is_mouse_button_pressed(MouseButton::Left) && volume_bar().contains(mouse.into());
        if volume_drag {
            volume = volume_at(mouse.0);
            s.player.set_volume(volume);
        }
        if is_mouse_button_released(MouseButton::Left) && volume_bar().contains(mouse.into()) {
            let _ = store(VOLUME_KEY, &format!("{volume:.2}"));
        }
        if is_mouse_button_pressed(MouseButton::Left) && !menu_open && mode_click(mode, mouse.into()) != mode {
            mode = mode_click(mode, mouse.into());
            let _ = store(MODE_KEY, &[(mode.slant, "slant"), (mode.multi, "multi")].iter().filter(|m| m.0).map(|m| m.1).collect::<Vec<_>>().join(" "));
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
            match random_box_at(schemes.len(), mouse.into()).filter(|_| menu_open) {
                Some(i) => {
                    let name = &schemes[i].name;
                    picked = if picked.contains(name) { picked.iter().filter(|p| *p != name).cloned().collect() } else { [picked, vec![name.clone()]].concat() };
                    let _ = store(RANDOM_KEY, &picked.join("\n"));
                }
                None => {
                    // the item after the schemes is random
                    let (open, sel) = dropdown_click(menu_open, if random { schemes.len() } else { scheme }, schemes.len() + 1, mouse.into());
                    menu_open = open;
                    random = sel == schemes.len();
                    scheme = if random { scheme } else { sel };
                }
            }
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
        let now_chosen = if random { RANDOM_CHOICE } else { schemes[scheme].name.as_str() };
        if now_chosen != chosen {
            chosen = now_chosen.to_string();
            let _ = store(CHOICE_KEY, &chosen);
        }
        // replan only when something the plan depends on changed: new words, other schemes, or a moved start
        let blocks: Vec<Scheme> = if random { random_blocks(&schemes, &picked, seed, word_bars(&s.grid)).into_iter().cloned().collect() } else { vec![schemes[scheme].clone()] };
        let key = (seed, blocks, word_bars(&s.grid), mode);
        if plan_key.as_ref() != Some(&key) {
            plan = plan_for(&words, &pools(mode), seed, &key.1.iter().collect::<Vec<_>>(), &s.grid);
            plan_key = Some(key);
        }
        // hovering a button explains it in the status line
        let hint = (!menu_open).then(|| control_at(mouse.into()).map(control_hint).or_else(|| mode_hint(mouse.into()))).flatten();
        draw_frame(&s.grid, &plan, &playing_name(&plan, plan_key.as_ref().map_or(&[], |k| &k.1), random, &s.grid, pos), pos, hint.unwrap_or(&status));
        draw_seek_bar(&bar, &s.grid, pos, s.duration, s.drag.is_some());
        draw_controls(s.player.playing(), tapping, mouse.into());
        draw_button_bar(&schemes, scheme, menu_open, mode, &RandomView { picked: &picked, on: random }, mouse.into());
        draw_top_left(volume, mouse.into());
        next_frame().await
    }
}
