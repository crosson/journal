// What the page knows about the open journal, and loading it.

import * as api from "./api.js";

export const state = {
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
};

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
    const next = await api.posts(topicId, list.posts.length);
    list.posts.push(...next.posts);
    list.more = next.more;
  }
  state.lists.set(topicId, list);
  for (const post of [...list.pinned, ...list.posts]) {
    if (post.open) state.postOpen.add(post.id);
  }
}

export async function loadMorePosts(topicId) {
  const list = state.lists.get(topicId);
  const next = await api.posts(topicId, list.posts.length);
  list.posts.push(...next.posts);
  list.more = next.more;
}

// Load an open post's words and comments, as many as were shown before.
export async function loadDetail(postId) {
  const before = state.details.get(postId);
  const want = before ? before.comments.length : 0;
  const detail = await api.post(postId);
  const page = await api.comments(postId, 0);
  const comments = page.comments;
  let more = page.more;
  while (more && comments.length < want) {
    const next = await api.comments(postId, comments.length);
    comments.push(...next.comments);
    more = next.more;
  }
  state.details.set(postId, { detail, comments, more });
}

export async function loadMoreComments(postId) {
  const found = state.details.get(postId);
  const next = await api.comments(postId, found.comments.length);
  found.comments.push(...next.comments);
  found.more = next.more;
}

// Everything again, after a change. Open posts are marked read again,
// since you can see what changed.
export async function loadAll() {
  state.quotes.clear();
  await loadTopics();
  for (const topic of state.topics) {
    await loadList(topic.id);
  }
  for (const postId of state.postOpen) {
    await loadDetail(postId);
    await markRead(postId);
  }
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
