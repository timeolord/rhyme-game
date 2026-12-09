// what differs between the desktop and browser builds: playing the beat, where a beat's grid comes from,
// where the data files live, and where saved rhyme schemes are kept
#[cfg(not(target_arch = "wasm32"))]
pub use native::*;
#[cfg(target_arch = "wasm32")]
pub use web::*;

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use kira::sound::PlaybackState;
    use kira::sound::static_sound::{StaticSoundData, StaticSoundHandle};
    use kira::{AudioManager, AudioManagerSettings, DefaultBackend, Tween};

    pub const RHYMES_FILE: &str = "02_corpus/output/rhymes.json";
    pub const SCHEMES_FILE: &str = "_shared/schemes.txt";

    // kira plays the beat on a loop; the manager has to stay alive for the sound to keep playing
    pub struct Player {
        _manager: AudioManager,
        handle: StaticSoundHandle,
    }

    pub fn open_player(wav: &str) -> Player {
        let mut manager = AudioManager::<DefaultBackend>::new(AudioManagerSettings::default()).expect("audio device");
        let sound = StaticSoundData::from_file(wav).unwrap_or_else(|e| panic!("{wav}: {e}"));
        let handle = manager.play(sound.loop_region(..)).expect("play");
        Player { _manager: manager, handle }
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
    }

    // the desktop game gets its one beat from the command line, so nothing new ever arrives
    pub fn next_beat() -> Option<(String, Player)> {
        None
    }

    // saved schemes live in the schemes file itself, so the whole list is written back
    pub fn stored_schemes() -> Option<String> {
        None
    }

    pub fn store_schemes(all: &str, _own: &str) -> Result<String, String> {
        std::fs::write(SCHEMES_FILE, all).map(|_| format!("saved to {SCHEMES_FILE}")).map_err(|e| e.to_string())
    }

    // the desktop game always starts on the first scheme
    pub fn stored_choice() -> Option<String> {
        None
    }

    pub fn store_choice(_name: &str) {}

    pub const CAN_QUIT: bool = true;
}

#[cfg(target_arch = "wasm32")]
mod web {
    // the page (04_web/site/game.js) provides these; it decodes and plays the beat with web audio and runs the analysis.
    // macroquad's loader puts plugin functions in the "env" import module
    #[link(wasm_import_module = "env")]
    unsafe extern "C" {
        fn rg_audio_position() -> f64;
        fn rg_audio_playing() -> u32;
        fn rg_audio_pause();
        fn rg_audio_resume();
        fn rg_audio_seek(t: f64);
        fn rg_message_len(channel: u32) -> i32;
        fn rg_message_take(channel: u32, ptr: *mut u8);
        fn rg_store_schemes(ptr: *const u8, len: usize);
        fn rg_store_choice(ptr: *const u8, len: usize);
    }

    pub const RHYMES_FILE: &str = "rhymes.json";
    pub const SCHEMES_FILE: &str = "schemes.txt";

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
    }

    // text the page has waiting on a channel: the game asks for the length, makes room, and the page copies it in
    fn take(channel: u32) -> Option<String> {
        let len = unsafe { rg_message_len(channel) };
        (len >= 0).then(|| {
            let mut buf = vec![0u8; len as usize];
            unsafe { rg_message_take(channel, buf.as_mut_ptr()) };
            String::from_utf8_lossy(&buf).into_owned()
        })
    }

    // channel 0: a freshly analyzed beat's grid, as the same json 01_analyze writes, which the page is already playing
    pub fn next_beat() -> Option<(String, Player)> {
        take(0).map(|json| (json, Player))
    }

    // channel 1: the schemes this browser's player saved themselves, merged over the templates at startup
    pub fn stored_schemes() -> Option<String> {
        take(1)
    }

    // only the player's own schemes are kept, so templates added to the site later still show up
    pub fn store_schemes(_all: &str, own: &str) -> Result<String, String> {
        unsafe { rg_store_schemes(own.as_ptr(), own.len()) };
        Ok(String::from("saved in this browser"))
    }

    // channel 2: the name of the scheme picked last time
    pub fn stored_choice() -> Option<String> {
        take(2)
    }

    pub fn store_choice(name: &str) {
        unsafe { rg_store_choice(name.as_ptr(), name.len()) }
    }

    pub const CAN_QUIT: bool = false;
}
