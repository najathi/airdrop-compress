const byId = (id) => document.getElementById(id);
const [drop, input, options, list] = ["drop", "files", "options", "list"].map(byId);

const TYPES = { webp: "image/webp", avif: "image/avif", jpg: "image/jpeg", png: "image/png", md: "text/markdown" };
const QUALITY = { webp: 80, avif: 60, jpeg: 82 };
const KEY = "dropfold-options";

// Options ------------------------------------------------------------------

const controls = options.elements;
let quality = { ...QUALITY };

function restore() {
  let saved = {};
  try {
    saved = JSON.parse(localStorage.getItem(KEY)) ?? {};
  } catch {
    // Private windows may block storage; the defaults work.
  }
  quality = { ...QUALITY, ...saved.quality };
  for (const name of ["format", "max_dimension", "target_size_kb", "metadata"]) {
    const known = [...controls[name].options].some((o) => o.value === saved[name]);
    if (known) controls[name].value = saved[name];
  }
  controls.seo_filenames.checked = saved.seo_filenames === true;
}

function show() {
  const format = controls.format.value;
  byId("quality-label").hidden = format === "auto";
  if (format !== "auto") controls.quality.value = quality[format];
  byId("quality-value").textContent = controls.quality.value;
}

options.addEventListener("input", (event) => {
  if (event.target === controls.quality) quality[controls.format.value] = Number(controls.quality.value);
  show();
  const values = Object.fromEntries(["format", "max_dimension", "target_size_kb", "metadata"].map((n) => [n, controls[n].value]));
  try {
    localStorage.setItem(KEY, JSON.stringify({ ...values, seo_filenames: controls.seo_filenames.checked, quality }));
  } catch {
    // Not remembered in private windows.
  }
});

// The same layout as the desktop app's settings.json.
const settings = () => JSON.stringify({ images: {
  format: controls.format.value,
  webp_quality: quality.webp,
  avif_quality: quality.avif,
  jpeg_quality: quality.jpeg,
  max_dimension: Number(controls.max_dimension.value),
  target_size_kb: Number(controls.target_size_kb.value),
  metadata: controls.metadata.value,
  seo_filenames: controls.seo_filenames.checked,
} });

// Converting ---------------------------------------------------------------

const jobs = [];
const waiting = [];
// Each worker holds whole photos in memory, so phones get one.
const limit = Math.min(3, Math.max(1, Math.floor((navigator.hardwareConcurrency || 2) / 2)));
const idle = [];
let running = 0;

function next() {
  while (waiting.length && running < limit) {
    const job = waiting.shift();
    const worker = idle.pop() ?? new Worker("worker.js", { type: "module" });
    running += 1;
    job.state = "Converting…";
    draw(job);
    const finish = (result) => {
      running -= 1;
      if (result.crashed) worker.terminate();
      else idle.push(worker);
      Object.assign(job, { state: "", ...result });
      draw(job);
      next();
    };
    worker.onmessage = ({ data }) => finish(data);
    worker.onerror = () => finish({ error: "The converter couldn't start. Reload the page and try again.", crashed: true });
    worker.postMessage({ file: job.file, settings: job.settings });
  }
}

function add(files) {
  for (const file of files) {
    const job = { file, settings: settings(), state: "Waiting", row: document.createElement("li") };
    jobs.push(job);
    waiting.push(job);
    list.prepend(job.row);
    draw(job);
  }
  next();
}

// Results ------------------------------------------------------------------

function size(bytes) {
  if (bytes < 1000) return `${bytes} B`;
  if (bytes < 1e6) return `${(bytes / 1000).toFixed(1)} KB`;
  return `${(bytes / 1e6).toFixed(1)} MB`;
}

function change(before, after) {
  const saved = Math.round(100 - (after / before) * 100);
  return saved >= 0 ? `${saved}% smaller` : `${-saved}% larger`;
}

function element(tag, className, text) {
  const node = document.createElement(tag);
  node.className = className;
  node.textContent = text;
  return node;
}

function save({ name, data }) {
  const link = document.createElement("a");
  link.href = URL.createObjectURL(new Blob([data], { type: TYPES[name.split(".").pop()] }));
  link.download = name;
  link.click();
  setTimeout(() => URL.revokeObjectURL(link.href), 60_000);
}

function draw(job) {
  const text = document.createElement("div");
  const after = job.files?.[0].data.length;
  const isText = job.files?.[0].name.endsWith(".md");
  const done = job.files && (isText ? `Converted to Markdown, ${size(after)}` : `${size(job.file.size)} to ${size(after)}, ${change(job.file.size, after)}`);
  text.append(element("div", "name", job.file.name), element("div", "detail", job.error ?? done ?? job.state));
  const saves = element("div", "saves", "");
  for (const file of job.files ?? []) {
    const button = element("button", "btn small", "Save");
    button.type = "button";
    button.setAttribute("aria-label", `Save ${file.name}`);
    button.addEventListener("click", () => save(file));
    saves.append(button);
  }
  job.row.className = job.error ? "failed" : "";
  job.row.replaceChildren(text, saves);

  const finished = jobs.filter((j) => j.files);
  const images = finished.filter((j) => !j.files[0].name.endsWith(".md"));
  const before = images.reduce((sum, j) => sum + j.file.size, 0);
  const now = images.reduce((sum, j) => sum + j.files[0].data.length, 0);
  const count = `${finished.length} of ${jobs.length} converted`;
  byId("summary").textContent = before ? `${count}, ${size(before)} to ${size(now)}` : count;
  byId("save-all").hidden = finished.length < 2;
  byId("results").hidden = false;
}

byId("save-all").addEventListener("click", async () => {
  for (const file of jobs.flatMap((job) => job.files ?? [])) {
    save(file);
    // Browsers drop downloads that start at the same moment.
    await new Promise((resolve) => setTimeout(resolve, 150));
  }
});

// Choosing files -----------------------------------------------------------

input.addEventListener("change", () => {
  add(input.files);
  input.value = "";
});
addEventListener("dragover", (event) => {
  event.preventDefault();
  drop.classList.add("over");
});
addEventListener("dragleave", (event) => {
  if (!event.relatedTarget) drop.classList.remove("over");
});
addEventListener("drop", (event) => {
  event.preventDefault();
  drop.classList.remove("over");
  add(event.dataTransfer.files);
});
addEventListener("paste", (event) => add(event.clipboardData.files));

restore();
show();
