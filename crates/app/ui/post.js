// An open post: its words and actions, then its comments, oldest first,
// then the comment box.

import * as api from "./api.js";
import { commentActions, commentChoices, postActions } from "./actions.js";
import { button, el, setSafeHtml } from "./dom.js";
import { fillMentions } from "./mentions.js";
import * as forms from "./forms.js";
import { act, hooks, write } from "./hooks.js";
import { openMenu } from "./menu.js";
import { canReveal, noteLine, noteText } from "./notes.js";
import { person } from "./sigil.js";
import { canWrite, isMod, isMuted, loadMoreComments, state } from "./state.js";
import { ago } from "./time.js";
import { createImageQueue, imageLoadWanted } from "./image-loader.mjs";

const queueImageLoad = createImageQueue(2);
const imageRequests = new Map();
const activeImageRequests = new Map();
// Images already fetched for open posts, so a redraw shows them again
// without asking the image host twice. Dropped when the post closes.
const shownImages = new Map();
// Images that failed for open posts, so a redraw does not ask the
// image host again and again. Dropped when the post closes.
const failedImages = new Map();
// The time keeps ids from an earlier page load from clashing with
// cancels the app still remembers.
const imageSession = Date.now().toString(36);
let nextImageRequest = 1;

export function cancelPostImageLoads(postId) {
  cancelImageRequests((request) => request.postId === postId);
}

export function cancelTopicImageLoads(topicId) {
  cancelImageRequests((request) => request.topicId === topicId);
}

export function cancelAutomaticImageLoads() {
  cancelImageRequests((request) => request.automatic);
}

export function cancelAllImageLoads() {
  cancelImageRequests(() => true);
}

function cancelImageRequests(shouldCancel) {
  for (const [id, request] of activeImageRequests) {
    if (!shouldCancel(request)) continue;
    activeImageRequests.delete(id);
    imageRequests.delete(request.key);
    api.cancelImage(id).catch(() => {});
  }
  for (const [key, shown] of shownImages) {
    if (shouldCancel(shown)) shownImages.delete(key);
  }
  for (const [key, failed] of failedImages) {
    if (shouldCancel(failed)) failedImages.delete(key);
  }
}

export function postBody(post) {
  const body = el("div", "post-body");
  const found = state.details.get(post.id);
  if (!found) return body;
  const { detail, comments, more } = found;
  const item = detail.item;
  if (state.editing.has(item.id)) {
    body.append(forms.edit(item.id, true, item.topic, item.id));
  } else {
    body.append(words(item.id, detail.html, item.note, item.topic, detail.mentions, item.id));
  }
  body.append(postActions(item));
  if (comments.length > 0) {
    const list = el("ol", "comments");
    for (const comment of comments) list.append(commentItem(item, comment));
    body.append(list);
  }
  if (more) {
    const next = () => act(loadMoreComments(post.id).then(() => hooks.drawTopic(item.topic)));
    body.append(button("more", "Show more comments", next));
  }
  body.append(commentBox(item));
  // At the bottom of a long thread, the title is far up; close from here.
  body.append(button("link close-post", "▲ Close post", () => hooks.closePost(item)));
  return body;
}

function commentBox(item) {
  if (!canWrite()) return el("span");
  if (item.locked) return el("p", "note", "Locked: no new comments.");
  return forms.comment(item);
}

function commentItem(post, comment) {
  if (isMuted(comment.author) && !state.unfolded.has(comment.id)) return foldedComment(post, comment);
  const item = el("li", "comment");
  item.dataset.comment = comment.id;
  item.addEventListener("contextmenu", (event) => {
    if (!canWrite() || keepBrowserMenu(event)) return;
    openMenu(event, comment.id, commentChoices(post, comment));
  });
  const meta = el("div", "meta");
  const who = el("span");
  who.append(person(comment.author, comment.author_name, comment.author_sigil));
  who.append(` · ${ago(comment.time)}`);
  meta.append(who);
  meta.append(commentActions(post, comment));
  item.append(meta);
  for (const quoteId of comment.quotes) item.append(quote(quoteId, post));
  if (state.editing.has(comment.id)) {
    item.append(forms.edit(comment.id, false, post.topic, post.id));
  } else {
    item.append(words(comment.id, comment.html, comment.note, post.topic, comment.mentions, post.id));
  }
  return item;
}

// A comment from someone you muted folds to one line, so the thread
// keeps no holes (SPEC §9.5).
function foldedComment(post, comment) {
  const item = el("li", "comment");
  item.dataset.comment = comment.id;
  const line = el("p", "note");
  const show = () => {
    state.unfolded.add(comment.id);
    hooks.drawTopic(post.topic);
  };
  line.append("A comment from someone you muted · ", button("link", "Show", show));
  item.append(line);
  return item;
}

// Right-clicking selected text or a text box keeps the usual menu, so
// copy and paste still work there.
function keepBrowserMenu(event) {
  const typing = event.target.closest("textarea, input");
  return Boolean(typing) || String(window.getSelection()).length > 0;
}

// Shown words, or the note in their place with a way to see them anyway.
function words(id, html, note, topicId, mentions, postId) {
  const box = el("div", "words");
  if (html !== null) {
    setSafeHtml(box, html);
    fillMentions(box, mentions);
    checkedImages(box, postId, topicId);
    return box;
  }
  const revealed = state.revealed.get(id);
  const line = el("p", "note");
  line.append(noteLine(note, ""));
  if (note.status === "held" && isMod()) {
    line.append(" ", button("link", "Approve", () => write(api.approve(id))));
  }
  box.append(line);
  if (revealed) {
    const shown = el("div", "revealed");
    setSafeHtml(shown, revealed.html);
    fillMentions(shown, revealed.mentions);
    checkedImages(shown, postId, topicId);
    box.append(shown);
  } else if (canReveal(note)) {
    const show = async () => {
      state.revealed.set(id, await api.reveal(id));
      hooks.drawTopic(topicId);
    };
    box.append(button("link", "Show anyway", () => act(show())));
  }
  return box;
}

function checkedImages(box, postId, topicId) {
  if (!state.imagesAllowed || state.imagesOff) return;
  for (const link of box.querySelectorAll("a[data-image-hash]")) {
    const key = imageKey(postId, link);
    const shown = shownImages.get(key);
    if (shown) {
      link.replaceWith(imageElement(link.textContent, shown.blob));
      continue;
    }
    const failed = failedImages.get(key);
    if (failed) {
      showImageFailure(link, failed.message);
      continue;
    }
    link.textContent = `Load ${link.textContent}`;
    const loadLabel = link.textContent;
    let loading = false;
    let loaded = false;
    const load = async (automatic = false) => {
      if (loaded || loading) return;
      loading = true;
      link.setAttribute("aria-busy", "true");
      link.textContent = `Loading ${loadLabel.replace(/^Load /, "")}`;
      try {
        const bytes = await renderCheckedImage(link, postId, topicId, automatic);
        if (!bytes || !imageLoadWanted(state, postId, topicId, automatic)) return;
        const blob = new Blob([bytes], { type: "image/png" });
        shownImages.set(key, { postId, topicId, automatic, blob });
        if (!link.isConnected) return;
        link.replaceWith(imageElement(link.textContent, blob));
        loaded = true;
      } catch (error) {
        const message = typeof error === "string" ? error : error?.message;
        if (
          !link.isConnected
          || !imageLoadWanted(state, postId, topicId, automatic)
          || message?.includes("canceled")
        ) return;
        failedImages.set(key, { postId, topicId, automatic, message });
        showImageFailure(link, message);
        loaded = true;
      } finally {
        loading = false;
        if (link.isConnected) {
          link.removeAttribute("aria-busy");
          if (!loaded) link.textContent = loadLabel;
        }
      }
    };
    link.addEventListener("click", (event) => {
      if (loaded) return;
      event.preventDefault();
      if (loading) return;
      load();
    });
    // A redraw while a load runs makes a new link; join that load.
    const pending = [false, true].find((auto) => imageRequests.has(`${key}\n${auto}`));
    if (pending !== undefined) load(pending);
    else if (state.imagesAuto) load(true);
  }
}

function showImageFailure(link, message) {
  link.title = message || "The image could not be loaded.";
  link.textContent = "Image could not be loaded; open the link to view it";
}

function imageKey(postId, link) {
  return `${postId}\n${link.getAttribute("href")}\n${link.dataset.imageHash}`;
}

function imageElement(label, blob) {
  const image = el("img", "checked-image");
  image.alt = label.replace(/^(Load |Loading )?Image: /, "");
  const source = URL.createObjectURL(blob);
  image.addEventListener("load", () => URL.revokeObjectURL(source), { once: true });
  image.addEventListener("error", () => URL.revokeObjectURL(source), { once: true });
  image.src = source;
  return image;
}

function renderCheckedImage(link, postId, topicId, automatic) {
  const url = link.getAttribute("href");
  const hash = link.dataset.imageHash;
  const key = `${imageKey(postId, link)}\n${automatic}`;
  let request = imageRequests.get(key);
  if (!request) {
    request = queueImageLoad(
      async () => {
        const requestId = `image-${imageSession}-${nextImageRequest++}`;
        activeImageRequests.set(requestId, { postId, topicId, automatic, key });
        try {
          return await api.renderImage(url, hash, requestId);
        } finally {
          activeImageRequests.delete(requestId);
        }
      },
      () => imageLoadWanted(state, postId, topicId, automatic),
    ).finally(() => {
      if (imageRequests.get(key) === request) imageRequests.delete(key);
    });
    imageRequests.set(key, request);
  }
  return request;
}

// A quoted comment or post, fetched once and kept (SPEC §5).
function quote(quoteId, post) {
  const box = el("blockquote", "quote");
  const fill = (found) => {
    if (!found) {
      box.append(el("p", "note", "[not found]"));
    } else if (found.html === null) {
      const gone = found.note.status === "deleted";
      box.append(el("p", "note", gone ? "[deleted]" : noteText(found.note)));
    } else {
      const meta = el("div", "meta");
      const who = el("span");
      who.append(person(found.author, found.author_name, found.author_sigil), " wrote");
      meta.append(who);
      box.append(meta);
      const text = el("div", "words");
      setSafeHtml(text, found.html);
      fillMentions(text, found.mentions);
      checkedImages(text, post.id, post.topic);
      box.append(text);
    }
  };
  if (state.quotes.has(quoteId)) {
    fill(state.quotes.get(quoteId));
  } else {
    act(loadQuote(quoteId).then((found) => {
      state.quotes.set(quoteId, found);
      fill(found);
    }));
  }
  return box;
}

// A comment, or else the post: both come back as { author_name, html,
// note }, or null if it is neither.
async function loadQuote(quoteId) {
  const comment = await api.comment(quoteId);
  if (comment) return comment;
  try {
    const post = await api.post(quoteId);
    const item = post.item;
    return {
      author: item.author,
      author_name: item.author_name,
      author_sigil: item.author_sigil,
      html: post.html,
      note: item.note,
      mentions: post.mentions,
    };
  } catch {
    return null;
  }
}
