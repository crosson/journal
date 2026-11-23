// Sigils: a mirrored 5×5 grid in one of 16 colors (SPEC §4.7). Drawn from
// what the daemon sends, never worked out here, so it always matches.

import { el } from "./dom.js";
import { hooks } from "./hooks.js";
import { state } from "./state.js";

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

// What to call someone: your petname if you gave one, else their
// "~name". Petnames are the only names to trust fully (SPEC §5.4).
export function nameFor(id, name) {
  return state.petnames[id] ?? name;
}

// A person as shown: always the sigil next to the name. Click to open
// their page.
export function person(id, name, sigilData) {
  const named = id in state.petnames;
  const node = el("span", named ? "person named" : "person");
  node.append(sigil(sigilData), el("span", "name", nameFor(id, name)));
  node.title = named ? `${name} · your name for them` : name;
  node.addEventListener("click", (event) => {
    // Inside a post's title row, a click here opens the person, not the post.
    event.stopPropagation();
    hooks.openPerson(id);
  });
  return node;
}
