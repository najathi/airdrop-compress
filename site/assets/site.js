// Dropfold website - small progressive enhancements (the page works without JS).
(() => {
  "use strict";

  // Copy buttons: next to a <code> (data-copy) or with explicit text (data-copy-text).
  document.addEventListener("click", async (e) => {
    const btn = e.target.closest("[data-copy], [data-copy-text]");
    if (!btn) return;
    const text = btn.dataset.copyText ?? btn.parentElement.querySelector("code")?.textContent ?? "";
    try {
      await navigator.clipboard.writeText(text);
      const label = btn.textContent;
      btn.textContent = "Copied";
      setTimeout(() => (btn.textContent = label), 1500);
    } catch {
      /* clipboard unavailable (e.g. non-HTTPS preview): leave the text selectable */
    }
  });

  // Point the first button at this visitor's own system. Phones ask for "mobile" first:
  // Android also calls itself Linux, and an iPad calls itself a Mac.
  const agent = navigator.userAgent;
  const os = /android/i.test(agent) ? "android"
    : /iphone|ipad/i.test(agent) || (/mac/i.test(agent) && navigator.maxTouchPoints > 1) ? "ios"
    : /mac/i.test(agent) ? "mac" : /windows/i.test(agent) ? "windows" : /linux/i.test(agent) ? "linux" : "";
  const card = document.querySelector(`.platform[data-os="${os}"]`);
  const button = document.getElementById("get");
  if (card && button) {
    card.classList.add("yours");
    const link = card.querySelector(".btn");
    if (os !== "ios") Object.assign(button, { href: link.href, textContent: link.textContent.replace(/^Download (?!for).*/, `Download for ${card.querySelector("h3").textContent}`) });
  }

  // Close the mobile menu after choosing a link.
  const menu = document.querySelector(".menu");
  if (menu) {
    menu.addEventListener("click", (e) => { if (e.target.closest("a")) menu.removeAttribute("open"); });
    document.addEventListener("keydown", (e) => { if (e.key === "Escape") menu.removeAttribute("open"); });
  }
})();
