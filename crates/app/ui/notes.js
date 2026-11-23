// What shows in place of words that aren't shown (SPEC §9.5).

import { el } from "./dom.js";
import { person } from "./sigil.js";

export function noteText(note) {
  const by = note.by_name ? ` by ${note.by_name}` : "";
  const why = note.reason ? ` · ${note.reason.replaceAll("_", " ")}` : "";
  switch (note.status) {
    case "hidden":
      return `Hidden${by}${why}`;
    case "held":
      return "Waiting for a mod";
    case "pruned":
      return `Removed${by}${why}`;
    case "deleted":
      return "Deleted by its author";
    default:
      return "Not shown";
  }
}

// The same, with the mod's sigil next to their name.
export function noteLine(note, className) {
  const line = el("span", className);
  const why = note.reason ? ` · ${note.reason.replaceAll("_", " ")}` : "";
  if (note.by_name && (note.status === "hidden" || note.status === "pruned")) {
    line.append(note.status === "hidden" ? "Hidden by " : "Removed by ");
    line.append(person(note.by, note.by_name, note.by_sigil), why);
    return line;
  }
  line.textContent = noteText(note);
  return line;
}

// Hidden and held words are one click away. Removed ones are gone.
export function canReveal(note) {
  return note.status === "hidden" || note.status === "held";
}
