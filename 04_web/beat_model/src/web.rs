// the browser face of the analysis, built with wasm-bindgen and meant to run inside a web worker:
// init(weights) loads the model once, analyze(audio, progress) turns 22050 hz mono samples into the game's grid json
use crate::analysis::analyze as run_analysis;
use crate::{BeatThis, load, read_weights};
use burn::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;
use wasm_bindgen::prelude::*;

struct State {
    model: BeatThis,
    fb: Vec<f32>,
    device: Device,
}

// a worker is single threaded, so the loaded model just lives here between calls
thread_local! {
    static STATE: RefCell<Option<Rc<State>>> = const { RefCell::new(None) };
}

// webgpu when the browser offers it (and allow_gpu is set), burn's pure rust cpu backend otherwise;
// returns "webgpu", or "cpu: <why not webgpu>"
#[wasm_bindgen]
pub async fn init(weights: Vec<u8>, allow_gpu: bool) -> Result<String, JsError> {
    let gpu = if allow_gpu { Device::wgpu_options().init_async().await.map_err(|e| format!("{e:?}")) } else { Err(String::from("gpu turned off")) };
    let (device, backend) = match gpu {
        Ok(d) => (d, String::from("webgpu")),
        Err(why) => (Device::flex(), format!("cpu: {why}")),
    };
    let w = read_weights(&weights).map_err(|e| JsError::new(&e))?;
    let fb = w.get("logmel.fb").ok_or_else(|| JsError::new("weights have no logmel.fb"))?.1;
    let model = load(&w, &device).map_err(|e| JsError::new(&e))?;
    STATE.with(|s| *s.borrow_mut() = Some(Rc::new(State { model, fb, device })));
    Ok(backend)
}

// progress is called with (chunks done, chunks total)
#[wasm_bindgen]
pub async fn analyze(audio: Vec<f32>, progress: js_sys::Function) -> Result<String, JsError> {
    let state = STATE.with(|s| s.borrow().clone()).ok_or_else(|| JsError::new("call init first"))?;
    let report = |done: usize, total: usize| {
        let _ = progress.call2(&JsValue::NULL, &JsValue::from(done as u32), &JsValue::from(total as u32));
    };
    let a = run_analysis(&state.model, &state.fb, &audio, &state.device, &report).await.map_err(|e| JsError::new(&e))?;
    serde_json::to_string(&a).map_err(|e| JsError::new(&e.to_string()))
}
