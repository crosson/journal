// The one sort control (SPEC §5.2). Values match the daemon's `Sort`.

export const CHOICES = [
  ["latest_activity", "Latest activity"],
  ["newest_post", "Newest posts"],
  ["most_stars:week", "Most stars this week"],
  ["most_stars:month", "Most stars this month"],
  ["most_stars:all_time", "Most stars of all time"],
  ["most_comments", "Most comments"],
];

// "most_stars:week" becomes { most_stars: "week" }, as the daemon reads it.
export function toSort(choice) {
  const [kind, window] = choice.split(":");
  return window ? { [kind]: window } : kind;
}

export function toChoice(sort) {
  if (typeof sort === "string") return sort;
  return `most_stars:${sort.most_stars}`;
}
