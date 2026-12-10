// Drawing the topics and their posts. Topics open like drawers; posts
// open as drawers inside them. Clicks change the state, then redraw.

import * as api from "./api.js";
import { postChoices, quotePostChoice, starChoice, watchChoice } from "./actions.js";
import { button, el } from "./dom.js";
import * as forms from "./forms.js";
import { act, hooks } from "./hooks.js";
import { openMenu } from "./menu.js";
import { noteLine } from "./notes.js";
import { cancelPostImageLoads, cancelTopicImageLoads, postBody } from "./post.js";
import {
  canWrite,
  isMod,
  loadDetail,
  loadMorePosts,
  markRead,
  state,
  topicHasUnread,
} from "./state.js";
import { person } from "./sigil.js";
import { ago } from "./time.js";

let page = null;

export function setUp(pageNode) {
  page = pageNode;
  hooks.drawTopic = drawTopic;
  hooks.editPost = editPost;
  hooks.closePost = (post) => act(closeKeepingPlace(post));
  hooks.quotePost = quotePost;
  hooks.showPost = showPost;
}

// Open a post's topic and drawer, then scroll to it, or to one of its
// comments if `commentId` is given.
async function showPost(post, commentId) {
  hooks.closePerson();
  state.topicOpen.set(post.topic, true);
  if (!state.postOpen.has(post.id)) await togglePost(post);
  drawAll();
  const comment = commentId
    ? page.querySelector(`[data-comment="${CSS.escape(commentId)}"]`)
    : null;
  const found = comment ?? page.querySelector(`[data-post="${CSS.escape(post.id)}"]`);
  if (found) found.scrollIntoView({ block: comment ? "center" : "start" });
  else hooks.report("That post is further down. Use “Show more posts” to find it.");
  await api.setDrawer(post.topic, true);
}

async function quotePost(post) {
  if (!state.postOpen.has(post.id)) await togglePost(post);
  forms.addQuote(post, post.id);
}

// Open the post if it isn't, then edit it with its words filled in.
async function editPost(post) {
  if (!state.details.has(post.id)) await loadDetail(post.id);
  state.postOpen.add(post.id);
  const detail = state.details.get(post.id).detail;
  forms.startEdit(post.id, detail.item.title, detail.words, post.topic, detail.mentions);
  await api.setDrawer(post.id, true);
}

export function drawAll() {
  if (state.setupOpen) return;
  keepFocus(() => page.replaceChildren(...state.topics.map(topicSection)));
}

// Redraw one topic in place, so the rest of the page doesn't move.
export function drawTopic(topicId) {
  if (state.setupOpen) return;
  const old = page.querySelector(`[data-topic="${CSS.escape(topicId)}"]`);
  const topic = state.topics.find((t) => t.id === topicId);
  if (old && topic) keepFocus(() => old.replaceWith(topicSection(topic)));
}

// A redraw makes new boxes; put the cursor back where you were typing.
export function keepFocus(draw) {
  const active = document.activeElement;
  const field = active?.dataset?.field;
  const start = active?.selectionStart;
  const end = active?.selectionEnd;
  draw();
  if (!field) return;
  const again = page.querySelector(`[data-field="${CSS.escape(field)}"]`);
  if (!again) return;
  again.focus();
  if (typeof start === "number") again.setSelectionRange(start, end);
}

// May you start a post here? Mods-only topics need a mod (SPEC §6.2).
function canPost(topic) {
  if (!canWrite() || topic.archived) return false;
  return topic.post_rights === "members" || isMod();
}

function topicSection(topic) {
  const open = state.topicOpen.get(topic.id);
  const section = el("section", open ? "topic open" : "topic");
  section.dataset.topic = topic.id;
  const head = button("topic-head", "", () => act(toggleTopic(topic.id)));
  head.setAttribute("aria-expanded", String(open));
  head.append(dot(topicHasUnread(topic.id)), el("span", "title", topic.title));
  if (topic.archived) head.append(el("span", "tag", "Archived"));
  section.append(head);
  if (open) section.append(topicBody(topic));
  return section;
}

function topicBody(topic) {
  const body = el("div", "topic-body");
  if (topic.description) body.append(el("p", "quiet about", topic.description));
  if (canPost(topic)) body.append(forms.newPost(topic));
  const list = state.lists.get(topic.id);
  if (!list) return body;
  for (const post of [...list.pinned, ...list.posts]) {
    body.append(postSection(post));
  }
  if (list.pinned.length + list.posts.length === 0) {
    body.append(el("p", "quiet empty", "No posts yet."));
  }
  if (list.more) {
    const more = () => act(loadMorePosts(topic.id).then(() => drawTopic(topic.id)));
    body.append(button("more", "Show more posts", more));
  }
  return body;
}

function postSection(post) {
  const open = state.postOpen.has(post.id);
  const article = el("article", open ? "post open" : "post");
  article.dataset.post = post.id;
  const head = button("post-head", "", () => act(togglePost(post)));
  head.setAttribute("aria-expanded", String(open));
  const title = post.note
    ? noteLine(post.note, "title muted")
    : el("span", "title", post.title);
  head.append(dot(post.unread), title, postMeta(post));
  head.addEventListener("contextmenu", (event) => {
    if (!canWrite()) return;
    const extra = [quotePostChoice(post), watchChoice(post)].filter(Boolean);
    const choices = [starChoice(post), ...extra, ...postChoices(post)];
    openMenu(event, post.id, choices);
  });
  article.append(head);
  if (open) article.append(postBody(post));
  return article;
}

// "Pinned · ~name · 3h ago · 2 comments · ★ 4 · Locked". The star is
// gold if you starred it.
function postMeta(post) {
  const meta = el("span", "meta");
  const parts = [];
  if (post.pinned) parts.push(el("span", "", "Pinned"));
  parts.push(person(post.author, post.author_name, post.author_sigil));
  parts.push(el("span", "", ago(post.time)));
  if (post.comments > 0) parts.push(el("span", "", plural(post.comments, "comment")));
  if (post.stars > 0 || post.starred) {
    const count = post.stars > 0 ? ` ${post.stars}` : "";
    parts.push(el("span", post.starred ? "stars mine" : "stars", `★${count}`));
  }
  if (post.locked) parts.push(el("span", "", "Locked"));
  parts.forEach((part, at) => {
    if (at > 0) meta.append(" · ");
    meta.append(part);
  });
  return meta;
}

function dot(unread) {
  const node = el("span", unread ? "dot unread" : "dot");
  node.setAttribute("aria-label", unread ? "unread" : "");
  return node;
}

function plural(count, word) {
  return `${count} ${word}${count === 1 ? "" : "s"}`;
}

// Close a post from the bottom of its thread. Everything below it moves
// up, so bring its title row back into view under the sticky headers.
async function closeKeepingPlace(post) {
  if (state.postOpen.has(post.id)) await togglePost(post);
  const article = page.querySelector(`[data-post="${CSS.escape(post.id)}"]`);
  const topicHead = article?.closest("[data-topic]")?.querySelector(".topic-head");
  if (!article || !topicHead) return;
  const below = topicHead.getBoundingClientRect().bottom;
  const top = article.getBoundingClientRect().top;
  if (top < below || top > window.innerHeight) window.scrollBy(0, top - below);
}

async function toggleTopic(topicId) {
  const open = !state.topicOpen.get(topicId);
  state.topicOpen.set(topicId, open);
  if (!open) cancelTopicImageLoads(topicId);
  drawTopic(topicId);
  await api.setDrawer(topicId, open);
}

async function togglePost(post) {
  const open = !state.postOpen.has(post.id);
  if (open) {
    state.postOpen.add(post.id);
    if (!state.details.has(post.id)) await loadDetail(post.id);
    await markRead(post.id);
  } else {
    state.postOpen.delete(post.id);
    state.details.delete(post.id);
    cancelPostImageLoads(post.id);
  }
  drawTopic(post.topic);
  await api.setDrawer(post.id, open);
}
