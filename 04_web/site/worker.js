// runs beat_model's tracker (src/tracker.rs, the same code the desktop runs on a thread) off the main thread, so the
// page never freezes, even on the slow cpu fallback
import init, { init as load_model, version, id, decode, analyze } from "./pkg/beat_model.js";

const ready = init();

self.onmessage = async ({ data }) => {
  try {
    await ready;
    if (data.type === "init") {
      const backend = await load_model(new Uint8Array(data.weights), data.allowGpu !== false);
      self.postMessage({ type: "ready", backend, version: version() });
    } else if (data.type === "decode") {
      const bytes = new Uint8Array(data.bytes);
      const fileId = id(bytes);
      const { rate, channels, samples } = decode(bytes);
      self.postMessage({ type: "decoded", id: fileId, rate, channels, samples }, [samples.buffer]);
    } else if (data.type === "analyze") {
      const json = await analyze((done, total) => self.postMessage({ type: "progress", done, total }));
      self.postMessage({ type: "done", json });
    }
  } catch (e) {
    self.postMessage({ type: "error", message: String((e && e.message) || e) });
  }
};
