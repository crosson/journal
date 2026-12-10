// What the page knows about the open journal, and loading it.

import * as api from "./api.js";

export const state = {
  // Who you are here: { id, name, member, role, can_write }
  you: null,
  imagesAllowed: false,
  imagesOff: false,
  imagesAuto: false,
  topics: [],
  // topic id -> { pinned, posts, more }
  lists: new Map(),
  // topic id -> true or false
  topicOpen: new Map(),
  // post ids with an open drawer
  postOpen: new Set(),
  // post id -> { detail, comments, more }
  details: new Map(),
  // post or comment id -> revealed words
  revealed: new Map(),
  // comment id -> the comment, or null if it isn't one
  quotes: new Map(),
  // post id -> did you star it
  starred: new Map(),
  // Unsent words, by form: "post:TOPIC", "comment:POST", "edit:ID".
  // Kept here so a redraw never loses what you typed.
  drafts: new Map(),
  // topic ids with the new post form open
  composing: new Set(),
  // ids whose "…" menu is open
  menus: new Set(),
  // id -> what we are asking about it: "delete", "hide", "pin", or "lock"
  asking: new Map(),
  // ids being edited
  editing: new Set(),
  // People you muted, by identity id (SPEC §9.5).
  muted: new Set(),
  // Comments from muted people you chose to see anyway.
  unfolded: new Set(),
  // Your petnames: identity id -> name.
  petnames: {},
  // What people call themselves: identity id -> { display_name, bio }.
  profiles: {},
  // Which copy of `profiles` we have, so unchanged ones aren't sent again.
  profileStamp: null,
  // Whose page is showing, or null for the topics.
  personId: null,
  // The notifications page is showing.
  noticesOpen: false,
  // The search page is showing.
  searchOpen: false,
  // The mods' waiting-for-approval page is showing.
  waitingOpen: false,
  // The journal's info page is showing.
  infoOpen: false,
  // The page for running the journal is showing.
  manageOpen: false,
  // The list of journals you put away is showing.
  putAwayOpen: false,
  // A setup page (seed, passphrase) is showing. Nothing else may draw
  // over it, or what you are typing would vanish.
  setupOpen: false,
};

// Forget everything about the journal that was open, before opening
// another. Petnames and profiles are yours across journals, so they stay.
export function resetJournal() {
  state.you = null;
  state.imagesAllowed = false;
  state.imagesOff = false;
  state.imagesAuto = false;
  state.topics = [];
  for (const key of [
    "lists",
    "topicOpen",
    "details",
    "revealed",
    "quotes",
    "starred",
    "drafts",
    "asking",
    "unfolded",
  ]) {
    state[key].clear();
  }
  for (const key of ["postOpen", "composing", "menus", "editing"]) state[key].clear();
  state.personId = null;
  state.noticesOpen = false;
  state.searchOpen = false;
  state.waitingOpen = false;
  state.infoOpen = false;
  state.manageOpen = false;
  state.putAwayOpen = false;
}

export function draft(key) {
  if (!state.drafts.has(key)) {
    // `picks`: mention labels in the text, and who each one means.
    state.drafts.set(key, { title: "", text: "", quotes: [], picks: {} });
  }
  return state.drafts.get(key);
}

// What you may do here. Everything is off in an archived journal.
export function canWrite() {
  const you = state.you;
  return Boolean(you && you.member && you.can_write);
}

export function isMod() {
  return canWrite() && state.you.role !== null;
}

export function isAdmin() {
  return canWrite() && state.you.role === "admin";
}

export function isMine(item) {
  return Boolean(state.you) && item.author === state.you.id;
}

// A topic is open if you left it open. The admin topic (only mods post)
// starts open; any other starts closed.
function startsOpen(topic) {
  if (topic.open !== null) return topic.open;
  return topic.post_rights === "mods";
}

export async function loadTopics() {
  state.topics = await api.topics();
  for (const topic of state.topics) {
    if (!state.topicOpen.has(topic.id)) {
      state.topicOpen.set(topic.id, startsOpen(topic));
    }
  }
}

// Load a topic's posts again, as many as were shown before.
export async function loadList(topicId) {
  const before = state.lists.get(topicId);
  const want = before ? before.posts.length : 0;
  const list = await api.posts(topicId, 0);
  while (list.more && list.posts.length < want) {
    const next = await api.posts(topicId, list.next);
    list.posts.push(...next.posts);
    list.more = next.more;
    list.next = next.next;
  }
  state.lists.set(topicId, list);
  for (const post of [...list.pinned, ...list.posts]) {
    if (post.open) state.postOpen.add(post.id);
  }
}

export async function loadMorePosts(topicId) {
  const list = state.lists.get(topicId);
  const next = await api.posts(topicId, list.next);
  list.posts.push(...next.posts);
  list.more = next.more;
  list.next = next.next;
}

// Load an open post's words and comments, as many as were shown before.
export async function loadDetail(postId) {
  const before = state.details.get(postId);
  const want = before ? before.comments.length : 0;
  const newest = before?.newest ?? false;
  const detail = await api.post(postId);
  const page = await api.comments(postId, 0, newest);
  state.starred.set(postId, await api.starred(postId));
  const comments = page.comments;
  let more = page.more;
  while (more && comments.length < want) {
    const next = await api.comments(postId, comments.length, newest);
    comments.push(...next.comments);
    more = next.more;
  }
  state.details.set(postId, { detail, comments, more, newest });
}

export async function loadMoreComments(postId) {
  const found = state.details.get(postId);
  const next = await api.comments(postId, found.comments.length, found.newest);
  found.comments.push(...next.comments);
  found.more = next.more;
}

export async function setCommentOrder(postId, newest) {
  const found = state.details.get(postId);
  if (!found || found.newest === newest) return;
  const want = found.comments.length;
  const page = await api.comments(postId, 0, newest);
  const comments = page.comments;
  let more = page.more;
  while (more && comments.length < want) {
    const next = await api.comments(postId, comments.length, newest);
    comments.push(...next.comments);
    more = next.more;
  }
  found.comments = comments;
  found.more = more;
  found.newest = newest;
}

// Everything again, after a change. Open posts are marked read again,
// since you can see what changed.
export async function loadAll() {
  state.quotes.clear();
  state.imagesAllowed = await api.imagePolicy();
  state.you = await api.you();
  state.petnames = await api.petnames();
  await loadProfiles();
  await loadMutes();
  await loadTopics();
  for (const topic of state.topics) {
    await loadList(topic.id);
  }
  for (const postId of state.postOpen) {
    await loadDetail(postId);
    await markRead(postId);
  }
}

// Names and bios only come when they changed (reading them is slow in a
// big journal).
export async function loadProfiles() {
  const got = await api.profiles(state.profileStamp);
  if (got.profiles) state.profiles = got.profiles;
  state.profileStamp = got.stamp;
}

export async function loadMutes() {
  state.muted = new Set((await api.mutes()).people.map((p) => p.id));
}

export function isMuted(id) {
  return state.muted.has(id);
}

export function findPost(postId) {
  for (const list of state.lists.values()) {
    const found = [...list.pinned, ...list.posts].find((p) => p.id === postId);
    if (found) return found;
  }
  return null;
}

export async function markRead(postId) {
  const post = findPost(postId);
  if (!post || !post.unread) return;
  await api.markRead(postId, post.last_activity);
  post.unread = false;
}

export function topicHasUnread(topicId) {
  const list = state.lists.get(topicId);
  if (!list) return false;
  return [...list.pinned, ...list.posts].some((p) => p.unread);
}
