const { invoke } = window.__TAURI__.core;
const $ = (id) => document.getElementById(id);
const el = (tag, props = {}, ...children) => {
  const e = Object.assign(document.createElement(tag), props);
  e.append(...children);
  return e;
};
const size = (n) => n < 1000 ? `${n} B` : n < 1e6 ? `${Math.round(n / 1000)} KB` : n < 1e9 ? `${(n / 1e6).toFixed(1)} MB` : `${(n / 1e9).toFixed(2)} GB`;
const row = (title, hint, control, status = "") =>
  el("div", { className: `row ${status}` }, el("div", {}, title, el("small", { textContent: hint })), control);

let latest;
async function refresh() {
  latest = await invoke("snapshot");
  const { stats, items } = latest;
  $("state").textContent = stats.busy ? `Converting ${stats.busy} file${stats.busy > 1 ? "s" : ""}…` : latest.state;
  $("folder").textContent = latest.folder;
  $("pause").textContent = latest.paused ? "Resume" : "Pause";
  $("files").textContent = stats.today.files;
  $("today").textContent = size(Math.max(0, stats.today.before - stats.today.after));
  $("total").textContent = size(Math.max(0, stats.total.before - stats.total.after));
  $("items").replaceChildren(...items.map((i) =>
    row(i.name, i.status === "done" ? `${size(i.before)} to ${size(i.after)}` : i.message || i.status, "", i.status)));
  drawImages(latest.settings.images);
}

const save = async (key, value) => { await invoke("save", { patch: { images: { [key]: value } } }); await refresh(); };
const choice = (key, current, options) => el("span", {}, ...options.map(([value, label]) =>
  el("button", { textContent: label, className: value === current ? "on" : "", onclick: () => save(key, value) })));
const toggle = (key, on) => el("button", { textContent: on ? "On" : "Off", className: on ? "on" : "", onclick: () => save(key, !on) });

function drawImages(s) {
  $("images").replaceChildren(el("div", { className: "card" },
    row("Convert images", "HEIC, JPEG, PNG, TIFF, GIF, BMP, WebP and AVIF", toggle("enabled", s.enabled)),
    row("Format", "", choice("format", s.format, [["auto", "Auto"], ["webp", "WebP"], ["avif", "AVIF"], ["jpeg", "JPEG"]])),
    row("WebP quality", "75 to 85 looks like the original", choice("webp_quality", s.webp_quality, [[70, "70"], [75, "75"], [80, "80"], [85, "85"]])),
    row("Longest edge", "In pixels", choice("max_dimension", s.max_dimension, [[0, "Original"], [3840, "3840"], [2560, "2560"], [1920, "1920"]])),
    row("Lossless PNG graphics", "Exact copies of screenshots and logos", toggle("png_lossless", s.png_lossless)),
    row("Skip if the result is larger", "HEIC is always converted", toggle("skip_if_larger", s.skip_if_larger)),
    row("Web-friendly names", "“Beach Day.HEIC” becomes “beach-day.webp”", toggle("seo_filenames", s.seo_filenames))));
}

$("pause").onclick = () => invoke("set_paused", { paused: !latest.paused });
document.querySelectorAll("nav button").forEach((b) => b.onclick = () => {
  document.querySelectorAll("nav button").forEach((o) => o.classList.toggle("on", o === b));
  for (const id of ["activity", "images"]) $(id).hidden = id !== b.dataset.tab;
});
window.__TAURI__.event.listen("changed", refresh);
refresh();
