// what differs between the desktop and browser builds, kept as thin as the browser allows: where the beat library
// lives, how the beat tracker is reached (a thread here, a web worker there, both running beat_model's tracker),
// what plays the audio, and where small settings are kept. everything else is the same code on both
#[cfg(not(target_arch = "wasm32"))]
pub use native::*;
#[cfg(target_arch = "wasm32")]
pub use web::*;

use serde::Deserialize;

// keys for the small things kept between runs, the same on both builds
pub const SCHEMES_KEY: &str = "rhyme-game-schemes";
pub const CHOICE_KEY: &str = "rhyme-game-scheme";
pub const VOLUME_KEY: &str = "rhyme-game-volume";
pub const MODE_KEY: &str = "rhyme-game-mode";
pub const RANDOM_KEY: &str = "rhyme-game-random";

// a beat in the library; duration is unknown until it has been analyzed once
#[derive(Clone, Debug, Deserialize)]
pub struct Entry {
    pub id: String,
    pub name: String,
    pub duration: Option<f64>,
}

pub enum Event {
    // every beat in the library, newest first
    Library(Vec<Entry>),
    // what the beat tracker is up to, with how far along when that is known
    Status(String, Option<f32>),
    // a beat ready to go: its id, its grid json and its player, already playing
    Ready(String, String, Player),
    Failed(String),
}

// the events the page sends as json lines
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
enum PageEvent {
    Library { beats: Vec<Entry> },
    Status { text: String, progress: Option<f32> },
    Ready { id: String, json: String },
    Failed { text: String },
}

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use super::{Entry, Event};
    use beat_model::decode::{Decoded, decode};
    use beat_model::tracker::{Tracker, file_id, start};
    use kira::sound::PlaybackState;
    use kira::sound::static_sound::{StaticSoundData, StaticSoundHandle, StaticSoundSettings};
    use kira::{AudioManager, AudioManagerSettings, Decibels, DefaultBackend, Frame, Tween};
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use std::sync::mpsc::{Receiver, Sender, channel};

    pub const RHYMES_FILE: &str = "02_corpus/output/rhymes.json";
    pub const SCHEMES_FILE: &str = "_shared/schemes.txt";
    const WEIGHTS_FILE: &str = "01_analyze/output/beat_this_final0.safetensors";
    const BEATS_DIR: &str = "beats";
    // beats taken out of the library go here instead of being deleted
    const REMOVED_DIR: &str = "beats/removed";
    const GRIDS_DIR: &str = "01_analyze/output";
    const STORE_DIR: &str = "03_game/output";
    const AUDIO_EXTS: [&str; 13] = ["mp3", "wav", "flac", "ogg", "oga", "opus", "m4a", "mp4", "aac", "aif", "aiff", "caf", "mkv"];
    pub const ADD_LABEL: &str = "rescan beats/";
    pub const ADD_HINT: &str = "put beat files in beats/ and rescan, or drop one on this window";

    // small settings live in one text file per key, like the browser's local storage
    pub fn stored(key: &str) -> Option<String> {
        std::fs::read_to_string(format!("{STORE_DIR}/{key}.txt")).ok()
    }

    pub fn store(key: &str, value: &str) -> Result<String, String> {
        std::fs::create_dir_all(STORE_DIR).and_then(|_| std::fs::write(format!("{STORE_DIR}/{key}.txt"), value)).map(|_| format!("saved in {STORE_DIR}")).map_err(|e| e.to_string())
    }

    // the beat keeps looping until the next one replaces it
    pub struct Player {
        handle: StaticSoundHandle,
    }

    impl Player {
        pub fn position(&self) -> f64 {
            self.handle.position()
        }
        pub fn playing(&self) -> bool {
            self.handle.state() == PlaybackState::Playing
        }
        pub fn pause(&mut self) {
            self.handle.pause(Tween::default())
        }
        pub fn resume(&mut self) {
            self.handle.resume(Tween::default())
        }
        pub fn seek(&mut self, t: f64) {
            self.handle.seek_to(t)
        }
        // volume is a gain from 0 to 1, like the browser's gain node
        pub fn set_volume(&mut self, v: f32) {
            self.handle.set_volume(Decibels(if v > 0.0 { (20.0 * v.log10()).max(Decibels::SILENCE.0) } else { Decibels::SILENCE.0 }), Tween::default())
        }
    }

    impl Drop for Player {
        fn drop(&mut self) {
            self.handle.stop(Tween::default())
        }
    }

    enum Job {
        Scan,
        Open(String),
        AddFile(String, Vec<u8>),
        Remove(String),
    }

    enum Reply {
        Event(Event),
        Ready(String, String, Decoded),
    }

    // the library is beats/ itself, the tracker runs on a thread of its own the way the page runs it in a worker
    pub struct Beats {
        jobs: Sender<Job>,
        replies: Receiver<Reply>,
        manager: Option<AudioManager>,
    }

    impl Beats {
        pub fn start() -> Beats {
            let (jobs, job_rx) = channel();
            let (reply_tx, replies) = channel();
            let allow_gpu = !std::env::args().any(|a| a == "--cpu");
            std::thread::spawn(move || run(job_rx, reply_tx, allow_gpu));
            let _ = jobs.send(Job::Scan);
            let manager = AudioManager::<DefaultBackend>::new(AudioManagerSettings::default()).ok();
            Beats { jobs, replies, manager }
        }

        pub fn events(&mut self) -> Vec<Event> {
            let replies: Vec<Reply> = self.replies.try_iter().collect();
            replies
                .into_iter()
                .map(|r| match r {
                    Reply::Event(e) => e,
                    Reply::Ready(id, json, d) => match self.play(&d) {
                        Ok(p) => Event::Ready(id, json, p),
                        Err(e) => Event::Failed(format!("could not play it: {e}")),
                    },
                })
                .collect()
        }

        fn play(&mut self, d: &Decoded) -> Result<Player, String> {
            let manager = self.manager.as_mut().ok_or("no audio device")?;
            let frames: Arc<[Frame]> = d.samples.chunks_exact(d.channels).map(|f| Frame { left: f[0], right: f[f.len().min(2) - 1] }).collect();
            let sound = StaticSoundData { sample_rate: d.rate, frames, settings: StaticSoundSettings::default(), slice: None };
            manager.play(sound.loop_region(..)).map(|handle| Player { handle }).map_err(|e| e.to_string())
        }

        pub fn open(&mut self, id: &str) {
            let _ = self.jobs.send(Job::Open(id.to_string()));
        }

        pub fn add(&mut self) {
            let _ = self.jobs.send(Job::Scan);
        }

        pub fn add_file(&mut self, name: &str, bytes: Vec<u8>) {
            let _ = self.jobs.send(Job::AddFile(name.to_string(), bytes));
        }

        pub fn remove(&mut self, id: &str) {
            let _ = self.jobs.send(Job::Remove(id.to_string()));
        }
    }

    // a library entry and the file it came from
    struct Known {
        entry: Entry,
        path: PathBuf,
    }

    fn grid_path(name: &str) -> PathBuf {
        Path::new(GRIDS_DIR).join(name).join("analysis.json")
    }

    // a stored grid, when it was made from these exact bytes by this exact analysis
    fn stored_grid(name: &str, id: &str, version: Option<&str>) -> Option<serde_json::Value> {
        let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(grid_path(name)).ok()?).ok()?;
        (v["id"] == id && version.is_none_or(|ver| v["version"] == ver)).then_some(v)
    }

    fn scan() -> Vec<Known> {
        let mut files: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(BEATS_DIR)
            .map(|dir| dir.flatten().map(|e| e.path()).filter(|p| p.is_file() && p.extension().and_then(|x| x.to_str()).is_some_and(|x| AUDIO_EXTS.contains(&x.to_lowercase().as_str()))).collect::<Vec<_>>())
            .unwrap_or_default()
            .into_iter()
            .map(|p| (std::fs::metadata(&p).and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH), p))
            .collect();
        files.sort_by_key(|f| std::cmp::Reverse(f.0));
        files
            .into_iter()
            .filter_map(|(_, path)| {
                let id = file_id(&std::fs::read(&path).ok()?);
                let name = path.file_stem()?.to_string_lossy().into_owned();
                let duration = stored_grid(&name, &id, None).and_then(|v| v["duration"].as_f64());
                Some(Known { entry: Entry { id, name, duration }, path })
            })
            .collect()
    }

    // a dropped file goes into beats/ under a name that is free, unless the very same file is already there
    fn add_to_library(known: &[Known], name: &str, bytes: &[u8]) -> Result<String, String> {
        let id = file_id(bytes);
        if known.iter().any(|k| k.entry.id == id) {
            return Ok(id);
        }
        let path = Path::new(name);
        let (stem, ext) = (path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| String::from("beat")), path.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default());
        let target = (0..).map(|i| Path::new(BEATS_DIR).join(if i == 0 { format!("{stem}.{ext}") } else { format!("{stem} {i}.{ext}") })).find(|p| !p.exists()).ok_or("no free name")?;
        std::fs::create_dir_all(BEATS_DIR).and_then(|_| std::fs::write(&target, bytes)).map_err(|e| e.to_string())?;
        Ok(id)
    }

    fn remove_from_library(known: &[Known], id: &str) -> Result<(), String> {
        let k = known.iter().find(|k| k.entry.id == id).ok_or("that beat is gone")?;
        std::fs::create_dir_all(REMOVED_DIR).and_then(|_| std::fs::rename(&k.path, Path::new(REMOVED_DIR).join(k.path.file_name().unwrap_or_default()))).map_err(|e| e.to_string())
    }

    // decode the beat, reuse its stored grid when it is fresh, otherwise analyze and store it
    fn open(tracker: &Tracker, k: &Known, say: &dyn Fn(Event)) -> Result<(String, Decoded), String> {
        say(Event::Status(format!("decoding {}", k.entry.name), None));
        let decoded = decode(std::fs::read(&k.path).map_err(|e| e.to_string())?)?;
        if let Some(v) = stored_grid(&k.entry.name, &k.entry.id, Some(&tracker.version)) {
            return Ok((v.to_string(), decoded));
        }
        let progress = |done: usize, total: usize| say(Event::Status(format!("analyzing {}, part {done} of {total}", k.entry.name), Some(done as f32 / total.max(1) as f32)));
        let a = pollster::block_on(tracker.analyze(&decoded, &progress))?;
        let mut v = serde_json::to_value(&a).map_err(|e| e.to_string())?;
        v["id"] = k.entry.id.clone().into();
        v["version"] = tracker.version.clone().into();
        v["source"] = k.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default().into();
        let path = grid_path(&k.entry.name);
        std::fs::create_dir_all(path.parent().unwrap_or(Path::new(GRIDS_DIR))).and_then(|_| std::fs::write(&path, serde_json::to_string_pretty(&v).unwrap_or_default())).map_err(|e| format!("could not store the grid: {e}"))?;
        Ok((v.to_string(), decoded))
    }

    fn run(jobs: Receiver<Job>, replies: Sender<Reply>, allow_gpu: bool) {
        let say = |e: Event| {
            let _ = replies.send(Reply::Event(e));
        };
        let mut known = scan();
        say(Event::Library(known.iter().map(|k| k.entry.clone()).collect()));
        say(Event::Status(String::from("loading the beat tracker"), None));
        let tracker = match std::fs::read(WEIGHTS_FILE).map_err(|e| format!("{WEIGHTS_FILE}: {e}, see 01_analyze/CONTEXT.md")).and_then(|w| pollster::block_on(start(&w, allow_gpu))) {
            Ok(t) => t,
            Err(e) => return say(Event::Failed(format!("could not load the beat tracker: {e}"))),
        };
        say(Event::Status(if tracker.backend == "webgpu" { String::from("ready, running on your gpu") } else { format!("ready, running on your cpu, so analysis is slower ({})", tracker.backend) }, None));
        for job in jobs {
            let opened = match job {
                Job::Scan => None,
                Job::Open(id) => Some(Ok(id)),
                Job::AddFile(name, bytes) => Some(add_to_library(&known, &name, &bytes)),
                Job::Remove(id) => remove_from_library(&known, &id).err().map(Err),
            };
            known = scan();
            say(Event::Library(known.iter().map(|k| k.entry.clone()).collect()));
            let result = opened.map(|r| r.and_then(|id| known.iter().find(|k| k.entry.id == id).ok_or_else(|| String::from("that beat is gone")).and_then(|k| open(&tracker, k, &say).map(|(json, d)| (k.entry.id.clone(), json, d)))));
            match result {
                Some(Ok((id, json, decoded))) => {
                    let _ = replies.send(Reply::Ready(id, json, decoded));
                    known = scan();
                    say(Event::Library(known.iter().map(|k| k.entry.clone()).collect()));
                }
                Some(Err(e)) => say(Event::Failed(e)),
                None => {}
            }
        }
    }
}

#[cfg(target_arch = "wasm32")]
mod web {
    use super::{Event, PageEvent};

    // the page (04_web/site/game.js) provides these. it keeps the library in indexeddb, runs beat_model's tracker in
    // a worker and plays the decoded beat with web audio. macroquad's loader puts plugin functions in "env"
    #[link(wasm_import_module = "env")]
    unsafe extern "C" {
        fn rg_audio_position() -> f64;
        fn rg_audio_playing() -> u32;
        fn rg_audio_pause();
        fn rg_audio_resume();
        fn rg_audio_seek(t: f64);
        fn rg_audio_volume(v: f32);
        fn rg_message_len(channel: u32) -> i32;
        fn rg_message_take(channel: u32, ptr: *mut u8);
        fn rg_stored(key: *const u8, key_len: usize);
        fn rg_store(key: *const u8, key_len: usize, value: *const u8, value_len: usize);
        fn rg_beats_open(id: *const u8, len: usize);
        fn rg_beats_add();
        fn rg_beats_add_file(name: *const u8, name_len: usize, bytes: *const u8, len: usize);
        fn rg_beats_remove(id: *const u8, len: usize);
    }

    pub const RHYMES_FILE: &str = "rhymes.json";
    pub const SCHEMES_FILE: &str = "schemes.txt";
    pub const ADD_LABEL: &str = "add a beat";
    pub const ADD_HINT: &str = "pick an audio file, or drop one on the game";

    // text the page has waiting on a channel (0 events, 1 the answer to rg_stored): the game asks for the length,
    // makes room, and the page copies it in
    fn take(channel: u32) -> Option<String> {
        let len = unsafe { rg_message_len(channel) };
        (len >= 0).then(|| {
            let mut buf = vec![0u8; len as usize];
            unsafe { rg_message_take(channel, buf.as_mut_ptr()) };
            String::from_utf8_lossy(&buf).into_owned()
        })
    }

    pub fn stored(key: &str) -> Option<String> {
        unsafe { rg_stored(key.as_ptr(), key.len()) };
        take(1)
    }

    pub fn store(key: &str, value: &str) -> Result<String, String> {
        unsafe { rg_store(key.as_ptr(), key.len(), value.as_ptr(), value.len()) };
        Ok(String::from("saved in this browser"))
    }

    // the page owns the audio, so the player is just a handle to it
    pub struct Player;

    impl Player {
        pub fn position(&self) -> f64 {
            unsafe { rg_audio_position() }
        }
        pub fn playing(&self) -> bool {
            unsafe { rg_audio_playing() == 1 }
        }
        pub fn pause(&mut self) {
            unsafe { rg_audio_pause() }
        }
        pub fn resume(&mut self) {
            unsafe { rg_audio_resume() }
        }
        pub fn seek(&mut self, t: f64) {
            unsafe { rg_audio_seek(t) }
        }
        pub fn set_volume(&mut self, v: f32) {
            unsafe { rg_audio_volume(v) }
        }
    }

    pub struct Beats;

    impl Beats {
        pub fn start() -> Beats {
            Beats
        }

        pub fn events(&mut self) -> Vec<Event> {
            std::iter::from_fn(|| take(0))
                .map(|line| match serde_json::from_str::<PageEvent>(&line) {
                    Ok(PageEvent::Library { beats }) => Event::Library(beats),
                    Ok(PageEvent::Status { text, progress }) => Event::Status(text, progress),
                    Ok(PageEvent::Ready { id, json }) => Event::Ready(id, json, Player),
                    Ok(PageEvent::Failed { text }) => Event::Failed(text),
                    Err(e) => Event::Failed(format!("bad message from the page: {e}")),
                })
                .collect()
        }

        pub fn open(&mut self, id: &str) {
            unsafe { rg_beats_open(id.as_ptr(), id.len()) }
        }

        pub fn add(&mut self) {
            unsafe { rg_beats_add() }
        }

        pub fn add_file(&mut self, name: &str, bytes: Vec<u8>) {
            unsafe { rg_beats_add_file(name.as_ptr(), name.len(), bytes.as_ptr(), bytes.len()) }
        }

        pub fn remove(&mut self, id: &str) {
            unsafe { rg_beats_remove(id.as_ptr(), id.len()) }
        }
    }
}
