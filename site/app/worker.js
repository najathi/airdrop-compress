// Runs the converter off the page's main thread. app.js starts a new worker after a crash.
import init, { convert } from "./dropfold_web.js";

const ready = init().then(() => true, () => false);

onmessage = async ({ data: { file, settings } }) => {
  if (!(await ready)) {
    postMessage({ error: "The converter couldn't start. Check your connection, or update this browser.", crashed: true });
    return;
  }
  try {
    const made = convert(file.name, new Uint8Array(await file.arrayBuffer()), settings);
    postMessage({ files: made.map(({ name, data }) => ({ name, data })) });
  } catch (error) {
    // A panic leaves the converter's memory in an unknown state.
    const crashed = error instanceof WebAssembly.RuntimeError;
    postMessage({ error: crashed ? "The file is damaged, or too large for this browser" : error.message, crashed });
  }
};
