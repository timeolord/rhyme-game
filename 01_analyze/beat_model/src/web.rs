// the browser face of tracker.rs, built with wasm-bindgen and meant to run inside a web worker:
// init(weights, allow_gpu) loads the model once, then decode(bytes) gives samples to play and analyze(json) the grid
use crate::decode::{Decoded, decode as decode_bytes};
use crate::tracker::{Tracker, file_id, start};
use std::cell::RefCell;
use std::rc::Rc;
use wasm_bindgen::prelude::*;

// a worker is single threaded, so the loaded model and the last decoded beat just live here between calls
thread_local! {
    static TRACKER: RefCell<Option<Rc<Tracker>>> = const { RefCell::new(None) };
    static LAST: RefCell<Option<Rc<Decoded>>> = const { RefCell::new(None) };
}

fn js_err(e: impl std::fmt::Display) -> JsError {
    JsError::new(&e.to_string())
}

// returns "webgpu", or "cpu: <why not webgpu>"
#[wasm_bindgen]
pub async fn init(weights: Vec<u8>, allow_gpu: bool) -> Result<String, JsError> {
    let tracker = start(&weights, allow_gpu).await.map_err(js_err)?;
    let backend = tracker.backend.clone();
    TRACKER.with(|t| *t.borrow_mut() = Some(Rc::new(tracker)));
    Ok(backend)
}

#[wasm_bindgen]
pub fn version() -> Result<String, JsError> {
    TRACKER.with(|t| t.borrow().as_ref().map(|t| t.version.clone())).ok_or_else(|| js_err("call init first"))
}

#[wasm_bindgen]
pub fn id(bytes: &[u8]) -> String {
    file_id(bytes)
}

// the decoded beat, kept for analyze; the page gets {rate, channels, samples} with samples interleaved
#[wasm_bindgen]
pub fn decode(bytes: Vec<u8>) -> Result<js_sys::Object, JsError> {
    let d = decode_bytes(bytes).map_err(js_err)?;
    let out = js_sys::Object::new();
    let set = |k: &str, v: JsValue| js_sys::Reflect::set(&out, &k.into(), &v).map(|_| ()).map_err(|_| js_err("could not build the result"));
    set("rate", d.rate.into())?;
    set("channels", (d.channels as u32).into())?;
    set("samples", js_sys::Float32Array::from(d.samples.as_slice()).into())?;
    LAST.with(|l| *l.borrow_mut() = Some(Rc::new(d)));
    Ok(out)
}

// analyzes the beat decode was last called with; progress is called with (chunks done, chunks total)
#[wasm_bindgen]
pub async fn analyze(progress: js_sys::Function) -> Result<String, JsError> {
    let tracker = TRACKER.with(|t| t.borrow().clone()).ok_or_else(|| js_err("call init first"))?;
    let decoded = LAST.with(|l| l.borrow().clone()).ok_or_else(|| js_err("call decode first"))?;
    let report = |done: usize, total: usize| {
        let _ = progress.call2(&JsValue::NULL, &JsValue::from(done as u32), &JsValue::from(total as u32));
    };
    let a = tracker.analyze(&decoded, &report).await.map_err(js_err)?;
    serde_json::to_string(&a).map_err(js_err)
}
