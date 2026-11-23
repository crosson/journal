// "3h ago". Times are what the author's clock said, so a time in the
// future shows as "just now" (SPEC §11).

const MINUTE = 60 * 1000;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;

export function ago(time, now = Date.now()) {
  const gap = now - time;
  if (gap < MINUTE) return "just now";
  if (gap < HOUR) return `${Math.floor(gap / MINUTE)}m ago`;
  if (gap < DAY) return `${Math.floor(gap / HOUR)}h ago`;
  if (gap < 30 * DAY) return `${Math.floor(gap / DAY)}d ago`;
  return new Date(time).toLocaleDateString();
}
