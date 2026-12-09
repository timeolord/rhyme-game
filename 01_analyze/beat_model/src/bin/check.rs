// runs the fixture chunk through the burn model and compares against pytorch's logits
// usage: cargo run --profile native --bin check -- <weights.safetensors> <fixture.safetensors> <wgpu|flex>
use beat_model::{load, read_weights};
use burn::prelude::*;
use std::time::Instant;

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().collect();
    let (weights, fixture, backend) = (&args[1], &args[2], args.get(3).map_or("wgpu", String::as_str));
    let device = match backend {
        "flex" => Device::flex(),
        _ => Device::wgpu(Default::default()),
    };
    let w = read_weights(&std::fs::read(weights).map_err(|e| e.to_string())?)?;
    let fx = read_weights(&std::fs::read(fixture).map_err(|e| e.to_string())?)?;
    let model = load(&w, &device)?;
    let take = |name: &str| fx.get(name).ok_or(format!("fixture has no {name}"));
    let (shape, spect) = take("spect")?;
    let input = Tensor::<3>::from_data(TensorData::new(spect, shape.clone()), &device);

    let run = || {
        let (b, d) = model.forward(input.clone());
        (b.into_data().try_to_vec::<f32>().unwrap(), d.into_data().try_to_vec::<f32>().unwrap())
    };
    // first run includes shader compilation, the second is the real speed
    let t0 = Instant::now();
    let _ = run();
    let first = t0.elapsed();
    let t0 = Instant::now();
    let (beat, downbeat) = run();
    let second = t0.elapsed();

    let diff = |a: &[f32], b: &[f32]| a.iter().zip(b).map(|(x, y)| (x - y).abs()).fold(0.0f32, f32::max);
    let (bt, dt) = (take("beat")?.1, take("downbeat")?.1);
    println!("{backend}: {} frames, first run {first:.2?}, second {second:.2?}", shape[1]);
    println!("max abs diff vs pytorch: beat {:.2e}, downbeat {:.2e}", diff(&beat, &bt), diff(&downbeat, &dt));
    let peaks = |v: &[f32]| v.iter().filter(|&&x| x > 0.0).count();
    println!("frames above zero: beat {} vs {}, downbeat {} vs {}", peaks(&beat), peaks(&bt), peaks(&downbeat), peaks(&dt));
    Ok(())
}
