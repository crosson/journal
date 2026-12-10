// What you can do to a post or comment. The same choices show in two
// places: the "…" menu under an open post or on a comment line, and the
// menu you get by right-clicking. Mod tools stay out of sight in both.
//
// A choice either runs at once ({ label, run }) or asks first
// ({ label, ask }): delete asks "sure?", and hide, pin, and lock ask why.

import * as api from "./api.js";
import { button, el } from "./dom.js";
import { addQuote, startEdit } from "./forms.js";
import { hooks, write } from "./hooks.js";
import { cancelPostImageLoads } from "./post.js";
import { canWrite, findPost, isMine, isMod, setCommentOrder, state } from "./state.js";

export const REASONS = [
  ["spam", "spam"],
  ["off_topic", "off topic"],
  ["rules", "rules"],
  ["other", "other"],
];

function hasStar(postId) {
  const listed = findPost(postId);
  if (listed) return listed.starred;
  return state.starred.get(postId) === true;
}

// Quote the post in your comment. A closed post opens first, so you can
// write under it. Only shown words can be quoted.
export function quotePostChoice(post) {
  if (post.note || post.locked) return null;
  return { label: "Quote", run: () => hooks.quotePost(post) };
}

export function starChoice(post) {
  const on = hasStar(post.id);
  return {
    label: on ? "Unstar" : "Star",
    run: () => write(api.star(post.id, !on)),
  };
}

// Watch someone else's post to hear of new comments. Your own posts are
// always watched.
export function watchChoice(post) {
  if (isMine(post)) return null;
  const on = findPost(post.id)?.watched === true;
  return {
    label: on ? "Stop watching" : "Watch",
    run: () => write(api.setWatch(post.id, !on)),
  };
}

// Your edit and delete, then mod tools. `post` is a listed post or an
// open post's item; both have id, topic, author, note, pinned, locked.
export function postChoices(post) {
  const choices = [];
  if (isMine(post) && !post.note) {
    choices.push({ label: "Edit", run: () => hooks.editPost(post) });
  }
  if (isMine(post)) choices.push({ label: "Delete", ask: "delete" });
  if (isMod()) {
    choices.push(hideChoice(post));
    choices.push(post.pinned
      ? { label: "Unpin", run: () => write(api.pin(post.id, null)) }
      : { label: "Pin", ask: "pin" });
    choices.push(post.locked
      ? { label: "Unlock", run: () => write(api.lock(post.id, null)) }
      : { label: "Lock", ask: "lock" });
  }
  if (!isMine(post)) choices.push({ label: "Hide just for me", run: () => hideForMe(post) });
  return choices;
}

// Only this computer changes; nobody is told (SPEC §9.5).
function hideForMe(post) {
  state.postOpen.delete(post.id);
  cancelPostImageLoads(post.id);
  state.details.delete(post.id);
  write(api.setHidden(post.id, true).then(() => hooks.report("Hidden just for you. You can show it again from your page.")));
}

export function commentChoices(post, comment) {
  const choices = [];
  if (comment.html !== null && !post.locked) {
    choices.push({ label: "Quote", run: () => addQuote(post, comment.id) });
  }
  if (isMine(comment) && !comment.note) {
    const edit = () => startEdit(comment.id, null, comment.words, post.topic, comment.mentions);
    choices.push({ label: "Edit", run: edit });
  }
  if (isMine(comment) && comment.note?.status !== "deleted") {
    choices.push({ label: "Delete", ask: "delete" });
  }
  if (isMod()) choices.push(hideChoice(comment));
  return choices;
}

function hideChoice(item) {
  if (item.note?.status === "hidden") {
    return { label: "Unhide", run: () => write(api.unhide(item.id)) };
  }
  return { label: "Hide", ask: "hide" };
}

// The answer to a question: delete, or hide, pin, or lock for a reason.
export function answer(id, what, reason) {
  const work = what === "delete" ? api.remove(id) : api[what](id, reason);
  write(work.then(() => done(id)));
}

// The words of a question and its answers, as [label, pick] pairs.
export function questionFor(id, what) {
  if (what === "delete") {
    return {
      text: "Delete this for good?",
      answers: [["Delete", () => answer(id, "delete", null), "danger"]],
    };
  }
  const name = `${what[0].toUpperCase()}${what.slice(1)}`;
  return {
    text: `${name} because:`,
    answers: REASONS.map(([reason, label]) => [label, () => answer(id, what, reason), ""]),
  };
}

// The row under an open post's words: the star, then "…".
export function postActions(item) {
  const row = el("div", "actions");
  if (canWrite()) {
    const on = hasStar(item.id);
    const star = starChoice(item);
    row.append(button(on ? "link starred" : "link", on ? "★ Starred" : "☆ Star", star.run));
    const quote = quotePostChoice(item);
    if (quote) row.append(button("link", quote.label, quote.run));
    const watch = watchChoice(item);
    if (watch) row.append(button("link", watch.label, watch.run));
    addMenu(row, item.id, item.topic, postChoices(item));
  }
  const newest = state.details.get(item.id)?.newest ?? false;
  const order = button("link quiet post-sort", newest ? "Newest First" : "Oldest First", () => {
    Promise.resolve(setCommentOrder(item.id, !newest))
      .then(() => hooks.drawTopic(item.topic))
      .catch((error) => hooks.report(error));
  });
  row.append(order);
  return row;
}

// The links on a comment's line: quote, then "…" for the rest.
export function commentActions(post, comment) {
  const row = el("span", "actions");
  if (!canWrite()) return row;
  const choices = commentChoices(post, comment);
  const quote = choices.find((choice) => choice.label === "Quote");
  if (quote) row.append(button("link", quote.label, quote.run));
  const rest = choices.filter((choice) => choice !== quote);
  addMenu(row, comment.id, post.topic, rest);
  return row;
}

// "…", or the choices once it is open, or the question being asked.
function addMenu(row, id, topicId, choices) {
  if (choices.length === 0) return;
  const asking = state.asking.get(id);
  if (asking) {
    row.append(inlineQuestion(id, asking, topicId));
    return;
  }
  if (!state.menus.has(id)) {
    row.append(button("link more-menu", "…", () => toggle(id, topicId)));
    return;
  }
  for (const choice of choices) {
    const pick = choice.ask ? () => ask(id, choice.ask, topicId) : choice.run;
    row.append(button("link", choice.label, pick));
  }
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

function inlineQuestion(id, what, topicId) {
  const box = el("span", "question");
  const { text, answers } = questionFor(id, what);
  box.append(el("span", "", text));
  for (const [label, pick, className] of answers) {
    box.append(button(`link ${className}`, label, pick));
  }
  const cancel = () => {
    done(id);
    hooks.drawTopic(topicId);
  };
  box.append(button("link quiet", what === "delete" ? "Keep" : "Cancel", cancel));
  return box;
}
