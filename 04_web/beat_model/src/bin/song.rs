// runs the full browser analysis natively on the song fixture and compares it with 01_analyze's analysis.json
// usage: cargo run --release --bin song -- <weights.safetensors> <song.safetensors> <analysis.json> <wgpu|flex>
use beat_model::analysis::analyze;
use beat_model::{load, read_weights};
use burn::prelude::*;
use std::time::Instant;

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().collect();
    let device = match args.get(4).map(String::as_str) {
        Some("flex") => Device::flex(),
        _ => Device::wgpu(Default::default()),
    };
    let w = read_weights(&std::fs::read(&args[1]).map_err(|e| e.to_string())?)?;
    let audio = read_weights(&std::fs::read(&args[2]).map_err(|e| e.to_string())?)?.get("audio").ok_or("song has no audio")?.1;
    let reference: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&args[3]).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let fb = w.get("logmel.fb").ok_or("weights have no logmel.fb")?.1;
    let model = load(&w, &device)?;

    let t0 = Instant::now();
    let a = pollster::block_on(analyze(&model, &fb, &audio, &device, &|_, _| {}))?;
    println!("analyzed {:.0}s of audio in {:.2?}", a.duration, t0.elapsed());

    let list = |k: &str| reference[k].as_array().map(|v| v.iter().filter_map(|x| x.as_f64()).collect::<Vec<_>>()).unwrap_or_default();
    let (rb, rd) = (list("beats"), list("downbeats"));
    let worst = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(x, y)| (x - y).abs()).fold(0.0f64, f64::max);
    println!("bpm {} vs {}, start {:.2} vs {:.2}", a.bpm, reference["bpm"], a.start, reference["start"].as_f64().unwrap_or(0.0));
    println!("beats {} vs {}, worst offset {:.1} ms", a.beats.len(), rb.len(), 1000.0 * worst(&a.beats, &rb));
    println!("downbeats {} vs {}, worst offset {:.1} ms", a.downbeats.len(), rd.len(), 1000.0 * worst(&a.downbeats, &rd));
    Ok(())
}
