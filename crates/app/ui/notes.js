// What shows in place of words that aren't shown (SPEC §9.5).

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

// Hidden and held words are one click away. Removed ones are gone.
export function canReveal(note) {
  return note.status === "hidden" || note.status === "held";
}
