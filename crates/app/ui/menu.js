// The right-click menu: the same choices as "…", where you clicked. A
// choice that asks first (delete, or hide, pin, and lock) asks right in
// the menu. Escape, scrolling, or clicking elsewhere closes it.

import { questionFor } from "./actions.js";
import { button, el } from "./dom.js";

let menu = null;

export function closeMenu() {
  if (!menu) return;
  menu.remove();
  menu = null;
}

// Show `choices` for item `id` at the mouse.
export function openMenu(event, id, choices) {
  if (choices.length === 0) return;
  event.preventDefault();
  closeMenu();
  menu = el("div", "context-menu");
  menu.setAttribute("role", "menu");
  fill(id, choices);
  document.body.append(menu);
  place(event.clientX, event.clientY);
  menu.querySelector("button")?.focus();
}

function fill(id, choices) {
  menu.replaceChildren();
  for (const choice of choices) {
    const pick = () => {
      if (choice.ask) {
        ask(id, choice.ask);
      } else {
        closeMenu();
        choice.run();
      }
    };
    menu.append(item(choice.label, pick, ""));
  }
}

function ask(id, what) {
  const { text, answers } = questionFor(id, what);
  menu.replaceChildren(el("div", "menu-question", text));
  for (const [label, pick, className] of answers) {
    menu.append(item(label, () => {
      closeMenu();
      pick();
    }, className));
  }
  menu.append(item(what === "delete" ? "Keep" : "Cancel", closeMenu, "quiet"));
  menu.querySelector("button")?.focus();
}

function item(label, pick, className) {
  const node = button(`menu-item ${className}`, label, pick);
  node.setAttribute("role", "menuitem");
  return node;
}

// Keep the whole menu on screen.
function place(x, y) {
  const room = menu.getBoundingClientRect();
  const left = Math.min(x, window.innerWidth - room.width - 4);
  const top = Math.min(y, window.innerHeight - room.height - 4);
  menu.style.left = `${Math.max(4, left)}px`;
  menu.style.top = `${Math.max(4, top)}px`;
}

document.addEventListener("mousedown", (event) => {
  if (menu && !menu.contains(event.target)) closeMenu();
});
document.addEventListener("keydown", (event) => {
  if (event.key === "Escape") closeMenu();
});
window.addEventListener("scroll", closeMenu, true);
window.addEventListener("blur", closeMenu);
