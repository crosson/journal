// Sigils: a mirrored 5×5 grid in one of 16 colors (SPEC §4.7). Drawn from
// what the daemon sends, never worked out here, so it always matches.

import { el } from "./dom.js";

// `data` is { color, cells } from the daemon. `size` is "small" or "big".
export function sigil(data, size = "small") {
  const grid = el("span", `sigil ${size}`);
  grid.setAttribute("aria-hidden", "true");
  for (const row of data.cells) {
    for (const filled of row) {
      grid.append(el("span", filled ? `cell c${data.color}` : "cell"));
    }
  }
  return grid;
}

// A person as shown: always the sigil next to the name (SPEC §5.4).
export function person(name, sigilData) {
  const node = el("span", "person");
  node.append(sigil(sigilData), el("span", "name", name));
  return node;
}
