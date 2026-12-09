// a beat file's bytes to samples, the same way on the desktop and in the browser: symphonia decodes (plus a pure rust
// opus decoder), rubato resamples. so what plays and what gets analyzed never depends on the platform's own decoder
use rubato::audioadapter_buffers::owned::InterleavedOwned;
use rubato::{Fft, FixedSync, Resampler};
use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::codecs::registry::CodecRegistry;
use symphonia::core::common::Tier;
use symphonia::core::errors::Error;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;

use crate::analysis::SAMPLE_RATE;

// interleaved f32 samples at the file's own rate
pub struct Decoded {
    pub rate: u32,
    pub channels: usize,
    pub samples: Vec<f32>,
}

impl Decoded {
    pub fn frames(&self) -> usize {
        self.samples.len() / self.channels.max(1)
    }
}

fn codecs() -> CodecRegistry {
    let mut registry = CodecRegistry::new();
    symphonia::default::register_enabled_codecs(&mut registry);
    // a fallback, so a first party symphonia opus decoder takes over once there is one
    registry.register_audio_decoder_at_tier::<symphonia_opus::OpusDecoder>(Tier::Fallback);
    registry
}

// the file's first audio track, decoded whole; a packet that fails to decode is skipped like symphonia's examples do
pub fn decode(bytes: Vec<u8>) -> Result<Decoded, String> {
    let mss = MediaSourceStream::new(Box::new(std::io::Cursor::new(bytes)), Default::default());
    let mut format = symphonia::default::get_probe()
        .probe(&Hint::new(), mss, FormatOptions::default(), MetadataOptions::default())
        .map_err(|e| format!("not an audio file this game can read: {e}"))?;
    let track = format.default_track(TrackType::Audio).ok_or("the file has no audio track")?;
    let params = track.codec_params.as_ref().and_then(|p| p.audio()).ok_or("the audio track has no codec parameters")?;
    let mut decoder = codecs().make_audio_decoder(params, &AudioDecoderOptions::default()).map_err(|e| format!("no decoder for this audio: {e}"))?;
    let track_id = track.id;
    let (mut samples, mut spec) = (Vec::new(), None);
    while let Some(packet) = format.next_packet().map_err(|e| e.to_string())? {
        if packet.track_id != track_id {
            continue;
        }
        match decoder.decode(&packet) {
            Ok(buf) => {
                spec.get_or_insert_with(|| (buf.spec().rate(), buf.spec().channels().count()));
                let start = samples.len();
                samples.resize(start + buf.samples_interleaved(), 0.0f32);
                buf.copy_to_slice_interleaved(&mut samples[start..]);
            }
            Err(Error::DecodeError(_)) => (),
            Err(e) => return Err(e.to_string()),
        }
    }
    let (rate, channels) = spec.ok_or("the audio track decoded to nothing")?;
    Ok(Decoded { rate, channels, samples })
}

// the channels averaged, the way beat this downmixes
pub fn mono(d: &Decoded) -> Vec<f32> {
    d.samples.chunks_exact(d.channels).map(|f| f.iter().sum::<f32>() / d.channels as f32).collect()
}

// 22050 hz mono, what the beat tracker was trained on
pub fn analysis_input(d: &Decoded) -> Result<Vec<f32>, String> {
    let signal = mono(d);
    if d.rate as usize == SAMPLE_RATE {
        return Ok(signal);
    }
    let len = signal.len();
    let mut resampler = Fft::<f32>::new(d.rate as usize, SAMPLE_RATE, 1024, 1, FixedSync::Both).map_err(|e| e.to_string())?;
    let input = InterleavedOwned::new_from(signal, 1, len).map_err(|e| e.to_string())?;
    let mut out = resampler.process_all(&input, len, None).map_err(|e| e.to_string())?.take_data();
    // in u64, since len * 22050 overflows a wasm32 usize for anything over about 4 seconds at 44.1 khz
    out.truncate((len as u64 * SAMPLE_RATE as u64).div_ceil(d.rate as u64) as usize);
    Ok(out)
}
