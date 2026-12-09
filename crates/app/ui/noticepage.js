// The notifications page: what concerns you, newest first (SPEC §12.1).
// Opening it marks them all seen; new ones keep their dot until you leave.

import * as api from "./api.js";
import { button, el } from "./dom.js";
import { act, hooks } from "./hooks.js";
import { person } from "./sigil.js";
import { ago } from "./time.js";

let page = null;
// { notices, unseen, level } as last loaded.
let shown = null;

const LEVELS = [
  ["replies_and_mentions", "Replies, mentions, and what concerns you"],
  ["all", "All new posts and comments"],
  ["none", "Nothing"],
];

const PROOFS = ["bad-post", "stolen-key"];

const MOD_VERBS = {
  hide: "hid",
  unhide: "showed again",
  prune: "removed",
  lock: "locked",
  unlock: "unlocked",
  move: "moved",
};

export function setUp(pageNode) {
  page = pageNode;
}

export async function loadNotices() {
  shown = await api.notices();
}

// Words for one notice, after the person's name.
function what(notice) {
  const title = notice.title ? `“${notice.title}”` : "a post";
  const yours = notice.post === notice.id ? "your post" : "your words";
  switch (notice.kind) {
    case "reply":
      return `replied to your post ${title}`;
    case "quote":
      return `quoted you in ${title}`;
    case "mention":
      return `mentioned you in ${title}`;
    case "mod": {
      const why = notice.reason ? ` · ${notice.reason.replaceAll("_", " ")}` : "";
      return `${MOD_VERBS[notice.action] ?? notice.action} ${yours} in ${title}${why}`;
    }
    case "joined":
      return "joined with your invite";
    case "approved":
      return notice.post ? `approved your words in ${title}` : "approved you as a member";
    case "role":
      return `made you ${notice.role === "admin" ? "an admin" : "a mod"}`;
    case "archived":
      return "archived this journal";
    case "watched":
      return `commented on ${title}`;
    // Proof against a device, for mods (SPEC §9.7). Not forum rules: a
    // post built in a way our app never makes.
    case "bad-post":
      return `· a device of theirs sent a broken post that our app would never make. Their app may have been changed, or someone else may have this device key. Problem: ${notice.problem}. This app kept the proof.`;
    case "stolen-key":
      return "· a device of theirs signed two different entries as the same step. Someone else may have this device key. This app kept the proof.";
    default:
      return notice.post === notice.id ? `posted ${title}` : `commented on ${title}`;
  }
}

export function drawNotices() {
  if (!shown) return;
  const view = el("div", "notice-page");
  view.append(button("link back", "← Back", () => hooks.closeNotices()));
  view.append(el("h1", "", "Notifications"));
  view.append(levelPicker());
  if (shown.notices.length === 0) {
    view.append(el("p", "quiet", "Nothing yet. Replies, quotes, and mentions show up here."));
  }
  for (const notice of shown.notices) view.append(row(notice));
  page.replaceChildren(view);
}

function row(notice) {
  const line = button(notice.seen ? "notice" : "notice new", "", () => {
    if (notice.post) act(hooks.showPost({ id: notice.post, topic: notice.topic }));
    else if (PROOFS.includes(notice.kind)) hooks.openPerson(notice.who);
  });
  line.append(el("span", notice.seen ? "dot" : "dot unread"));
  const words = el("span", "notice-words");
  words.append(person(notice.who, notice.who_name, notice.who_sigil), ` ${what(notice)}`);
  line.append(words, el("span", "meta", ago(notice.time)));
  return line;
}

function levelPicker() {
  const label = el("label", "level");
  label.append(el("span", "quiet", "Tell me about "));
  const pick = el("select");
  for (const [value, text] of LEVELS) {
    const option = el("option", "", text);
    option.value = value;
    pick.append(option);
  }
  pick.value = shown.level;
  pick.addEventListener("change", () => {
    act(api.setNotifyLevel(pick.value).then(() => hooks.refresh()));
  });
  label.append(pick);
  return label;
}

// What came while you were away, by kind: "12 replies, 3 mentions".
export function awaySummary(notices) {
  const names = {
    reply: ["reply", "replies"],
    quote: ["quote", "quotes"],
    mention: ["mention", "mentions"],
    mod: ["mod action", "mod actions"],
    joined: ["person joined", "people joined"],
    watched: ["comment on watched posts", "comments on watched posts"],
    activity: ["new post or comment", "new posts and comments"],
    "bad-post": ["broken post", "broken posts"],
    "stolen-key": ["possibly stolen key", "possibly stolen keys"],
  };
  const counts = new Map();
  for (const notice of notices) {
    if (notice.seen) continue;
    counts.set(notice.kind, (counts.get(notice.kind) ?? 0) + 1);
  }
  const parts = [];
  for (const [kind, count] of counts) {
    const [one, many] = names[kind] ?? ["notice", "notices"];
    parts.push(`${count} ${count === 1 ? one : many}`);
  }
  return parts.join(", ");
}
