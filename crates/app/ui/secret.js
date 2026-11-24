// Passphrase boxes, and one "Show" box that shows them all at once, so
// you can check what you typed. Ours works the same on every system.

import { el } from "./dom.js";

export function secretBox(placeholder) {
  const box = el("input", "title-box");
  box.type = "password";
  box.placeholder = placeholder;
  box.autocomplete = "off";
  // Shown words must not go to a spell checker.
  box.spellcheck = false;
  return box;
}

export function showToggle(boxes) {
  const label = el("label", "show-secret");
  const check = el("input");
  check.type = "checkbox";
  check.addEventListener("change", () => {
    for (const box of boxes) box.type = check.checked ? "text" : "password";
  });
  label.append(check, "Show");
  return label;
}
