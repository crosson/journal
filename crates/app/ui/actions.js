// What you can do to a post or comment: star it, and the "…" menu with
// edit and delete (yours) and mod tools (if you are a mod). Mod tools
// stay out of sight until you open the menu.

import * as api from "./api.js";
import { button, el } from "./dom.js";
import { addQuote, startEdit } from "./forms.js";
import { hooks, write } from "./hooks.js";
import { canWrite, isMine, isMod, state } from "./state.js";

const REASONS = [
  ["spam", "spam"],
  ["off_topic", "off topic"],
  ["rules", "rules"],
  ["other", "other"],
];

// The row under an open post's words.
export function postActions(item, words) {
  const row = el("div", "actions");
  if (!canWrite()) return row;
  const on = state.starred.get(item.id) === true;
  const label = on ? "★ Starred" : "☆ Star";
  row.append(button(on ? "link starred" : "link", label, () => write(api.star(item.id, !on))));
  const choices = [];
  if (isMine(item) && !item.note) {
    choices.push(["Edit", () => startEdit(item.id, item.title, words, item.topic)]);
  }
  if (isMine(item)) choices.push(["Delete", () => ask(item.id, "delete", item.topic)]);
  if (isMod()) {
    choices.push(hideChoice(item, item.topic));
    choices.push(item.pinned
      ? ["Unpin", () => write(api.pin(item.id, null))]
      : ["Pin", () => ask(item.id, "pin", item.topic)]);
    choices.push(item.locked
      ? ["Unlock", () => write(api.lock(item.id, null))]
      : ["Lock", () => ask(item.id, "lock", item.topic)]);
  }
  addMenu(row, item.id, item.topic, choices);
  return row;
}

// The links on a comment's line: quote, and the "…" menu.
export function commentActions(post, comment) {
  const row = el("span", "actions");
  if (!canWrite()) return row;
  if (comment.html !== null && !post.locked) {
    row.append(button("link", "Quote", () => addQuote(post, comment.id)));
  }
  const choices = [];
  if (isMine(comment) && !comment.note) {
    choices.push(["Edit", () => startEdit(comment.id, null, comment.words, post.topic)]);
  }
  if (isMine(comment) && comment.note?.status !== "deleted") {
    choices.push(["Delete", () => ask(comment.id, "delete", post.topic)]);
  }
  if (isMod()) choices.push(hideChoice(comment, post.topic));
  addMenu(row, comment.id, post.topic, choices);
  return row;
}

function hideChoice(item, topicId) {
  if (item.note?.status === "hidden") {
    return ["Unhide", () => write(api.unhide(item.id))];
  }
  return ["Hide", () => ask(item.id, "hide", topicId)];
}

// "…", or the choices once it is open, or the question being asked.
function addMenu(row, id, topicId, choices) {
  if (choices.length === 0) return;
  const asking = state.asking.get(id);
  if (asking) {
    row.append(question(id, asking, topicId));
    return;
  }
  if (!state.menus.has(id)) {
    row.append(button("link more-menu", "…", () => toggle(id, topicId)));
    return;
  }
  for (const [label, choose] of choices) row.append(button("link", label, choose));
  row.append(button("link quiet", "Close", () => toggle(id, topicId)));
}

function toggle(id, topicId) {
  if (state.menus.has(id)) state.menus.delete(id);
  else state.menus.add(id);
  hooks.drawTopic(topicId);
}

function ask(id, what, topicId) {
  state.asking.set(id, what);
  hooks.drawTopic(topicId);
}

function done(id) {
  state.asking.delete(id);
  state.menus.delete(id);
}

// Delete asks "sure?"; hide, pin, and lock ask why (SPEC §6.2).
function question(id, what, topicId) {
  const box = el("span", "question");
  const cancel = () => {
    done(id);
    hooks.drawTopic(topicId);
  };
  if (what === "delete") {
    box.append(el("span", "", "Delete this for good?"));
    const yes = () => write(api.remove(id).then(() => done(id)));
    box.append(button("link danger", "Delete", yes), button("link", "Keep", cancel));
    return box;
  }
  box.append(el("span", "", `${what[0].toUpperCase()}${what.slice(1)} because:`));
  for (const [reason, label] of REASONS) {
    const choose = () => write(api[what](id, reason).then(() => done(id)));
    box.append(button("link", label, choose));
  }
  box.append(button("link quiet", "Cancel", cancel));
  return box;
}
