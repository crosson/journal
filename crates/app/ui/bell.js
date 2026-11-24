// The bell in the top bar, with the number of notices not seen yet.

import { button, el } from "./dom.js";
import { hooks } from "./hooks.js";

const SVG = "http://www.w3.org/2000/svg";

// A plain bell, drawn with lines so it takes the text color.
function bellIcon() {
  const icon = document.createElementNS(SVG, "svg");
  icon.setAttribute("viewBox", "0 0 24 24");
  icon.setAttribute("width", "18");
  icon.setAttribute("height", "18");
  icon.setAttribute("aria-hidden", "true");
  const shape = document.createElementNS(SVG, "path");
  shape.setAttribute(
    "d",
    "M6 16V11a6 6 0 0 1 12 0v5l2 2H4z M10 20a2 2 0 0 0 4 0",
  );
  icon.append(shape);
  return icon;
}

// A magnifying glass that opens the search page.
export function searchButton() {
  const find = button("bell", "", () => hooks.openSearch());
  find.setAttribute("aria-label", "Search");
  const icon = document.createElementNS(SVG, "svg");
  icon.setAttribute("viewBox", "0 0 24 24");
  icon.setAttribute("width", "18");
  icon.setAttribute("height", "18");
  icon.setAttribute("aria-hidden", "true");
  const glass = document.createElementNS(SVG, "path");
  glass.setAttribute("d", "M10.5 4a6.5 6.5 0 1 0 0 13a6.5 6.5 0 1 0 0-13z M15.5 15.5L20 20");
  icon.append(glass);
  find.append(icon);
  return find;
}

export function makeBell() {
  const bell = button("bell", "", () => hooks.openNotices());
  bell.setAttribute("aria-label", "Notifications");
  bell.append(bellIcon(), el("span", "bell-count"));
  return bell;
}

export function setCount(bell, unseen) {
  const count = bell.querySelector(".bell-count");
  count.textContent = unseen > 0 ? String(Math.min(unseen, 99)) : "";
  bell.classList.toggle("has-new", unseen > 0);
}
