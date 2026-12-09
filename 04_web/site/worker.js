// runs the beat analysis wasm off the main thread so the page never freezes, even on the slow cpu fallback
import init, { init as load_model, analyze } from "./pkg/beat_model.js";

const ready = init();

self.onmessage = async ({ data }) => {
  try {
    await ready;
    if (data.type === "init") {
      const backend = await load_model(new Uint8Array(data.weights), data.allowGpu !== false);
      self.postMessage({ type: "ready", backend });
    } else if (data.type === "analyze") {
      const json = await analyze(data.audio, (done, total) => self.postMessage({ type: "progress", done, total }));
      self.postMessage({ type: "done", json });
    }
  } catch (e) {
    self.postMessage({ type: "error", message: String(e && e.message || e) });
  }
};
