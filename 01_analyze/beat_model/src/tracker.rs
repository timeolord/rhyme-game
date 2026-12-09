// what both builds use to get from a beat file to a grid: the model is loaded once with the gpu when there is one,
// then every beat goes through the same decode, resample and analysis. the desktop calls this from a thread, the
// browser from a web worker through web.rs
use crate::analysis::{Analysis, analyze};
use crate::decode::{Decoded, analysis_input};
use crate::{BeatThis, load, read_weights};
use burn::prelude::*;
use sha2::{Digest, Sha256};

// bump when the analysis changes in a way that moves grids, so grids stored by either build redo themselves
pub const ANALYSIS_VERSION: u32 = 2;

pub struct Tracker {
    model: BeatThis,
    fb: Vec<f32>,
    device: Device,
    // "webgpu" or "cpu: <why not the gpu>"
    pub backend: String,
    // what a stored grid has to have been made with to be reused: this analysis code and these exact weights
    pub version: String,
}

// a beat's identity in the library, the sha 256 of its bytes in hex
pub fn file_id(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

// the gpu when it can be had (and allow_gpu is set), burn's pure rust cpu backend otherwise
async fn pick_device(allow_gpu: bool) -> (Device, String) {
    let gpu = if allow_gpu { Device::wgpu_options().init_async().await.map_err(|e| format!("{e:?}")) } else { Err(String::from("gpu turned off")) };
    match gpu {
        Ok(d) => (d, String::from("webgpu")),
        Err(why) => (Device::flex(), format!("cpu: {why}")),
    }
}

pub async fn start(weights: &[u8], allow_gpu: bool) -> Result<Tracker, String> {
    let (device, backend) = pick_device(allow_gpu).await;
    let w = read_weights(weights)?;
    let fb = w.get("logmel.fb").ok_or("weights have no logmel.fb")?.1;
    let model = load(&w, &device)?;
    Ok(Tracker { model, fb, device, backend, version: format!("{ANALYSIS_VERSION}-{}", &file_id(weights)[..12]) })
}

impl Tracker {
    // progress is called with (chunks done, chunks total)
    pub async fn analyze(&self, decoded: &Decoded, progress: &dyn Fn(usize, usize)) -> Result<Analysis, String> {
        analyze(&self.model, &self.fb, &analysis_input(decoded)?, &self.device, progress).await
    }
}
