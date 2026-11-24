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

// The name they give themself, if any. Anyone can claim any name.
export function ownName(id) {
  return state.profiles[id]?.display_name ?? null;
}

// What to call someone (SPEC §5.4): your petname if you gave one, the
// only name to trust fully; else the name they give themself; else their
// "~name".
export function nameFor(id, name) {
  return state.petnames[id] ?? ownName(id) ?? name;
}

// How sure that name is: "named" (yours), "claimed" (theirs), or "".
function kindOf(id) {
  if (id in state.petnames) return "named";
  if (ownName(id) !== null) return "claimed";
  return "";
}

// A person as shown: always the sigil next to the name. Click to open
// their page, unless `clickable` is false (as inside a checkbox's label).
export function person(id, name, sigilData, clickable = true) {
  const kind = kindOf(id);
  const node = el("span", `person ${kind}`.trim());
  node.append(sigil(sigilData), el("span", "name", nameFor(id, name)));
  const hints = {
    named: `${name} · your name for them`,
    claimed: `${name} · the name they gave themself`,
    "": name,
  };
  node.title = hints[kind];
  if (!clickable) return node;
  node.addEventListener("click", (event) => {
    // Inside a post's title row, a click here opens the person, not the post.
    event.stopPropagation();
    hooks.openPerson(id);
  });
  return node;
}
