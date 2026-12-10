// Writing forms: a new post, a comment, and an edit. What you type is
// kept in `state.drafts`, so a redraw never loses it.

import * as api from "./api.js";
import { applyImageChecks, imageBatch, imageLinks } from "./image-drafts.mjs";
import { button, el } from "./dom.js";
import { hooks, write } from "./hooks.js";
import { attachPicker, toEditable, toSaved } from "./mentions.js";
import { draft, state } from "./state.js";

// Post titles, as the spec allows (SPEC §13.8).
const MAX_TITLE = 200;
const MAX_QUOTES = 10;
const MAX_IMAGES_PER_CHECK = 10;

function titleBox(key) {
  const box = el("input", "title-box");
  box.type = "text";
  box.maxLength = MAX_TITLE;
  box.placeholder = "Title";
  box.dataset.field = `${key}:title`;
  box.value = draft(key).title;
  box.addEventListener("input", () => {
    draft(key).title = box.value;
  });
  return box;
}

// The text box, with the "@" picker under it. `postId` is the post the
// words go on, if any, so people in it come first.
function textBox(key, placeholder, postId) {
  const holder = el("div", "writer");
  const box = el("textarea", "text-box");
  let nextImage = 0;
  box.rows = 4;
  box.placeholder = placeholder;
  box.dataset.field = `${key}:text`;
  box.value = draft(key).text;
  box.addEventListener("input", () => {
    draft(key).text = box.value;
    nextImage = 0;
    checkImages.hidden = !imageLinks(box.value).length;
    result.textContent = "";
  });
  const checkImages = button("link image-check", "Check images", async () => {
    checkImages.disabled = true;
    box.disabled = true;
    result.textContent = "Checking…";
    try {
      const allLinks = imageLinks(draft(key).text);
      const batch = imageBatch(allLinks, nextImage, MAX_IMAGES_PER_CHECK);
      const errors = [];
      const checked = [];
      for (const link of batch.links) {
        try {
          const result = await api.checkImage(link.url);
          checked.push({ ...link, hash: result.hash });
        } catch (error) {
          errors.push(typeof error === "string" ? error : error?.message || "An image could not be checked.");
        }
      }
      // The draft is gone if it was sent or canceled during the checks.
      if (!state.drafts.has(key)) return;
      const text = applyImageChecks(draft(key).text, checked);
      nextImage = batch.next;
      draft(key).text = text;
      showText(box, key, text);
      result.textContent = errors.length
        ? errors.join(" ")
        : batch.more ? "Checked 10 images. Check again for more." : "Images checked.";
    } finally {
      checkImages.disabled = false;
      box.disabled = false;
    }
  });
  checkImages.hidden = !imageLinks(box.value).length;
  const result = el("span", "image-check-result");
  holder.append(box, attachPicker(box, key, postId), checkImages, result);
  return holder;
}

// A redraw during a check makes a new text box, so update that one too.
function showText(box, key, text) {
  box.value = text;
  const field = CSS.escape(`${key}:text`);
  const live = document.querySelector(`[data-field="${field}"]`);
  if (live && live !== box && live.value !== text) live.value = text;
}

// The words and mentions to send (SPEC §12.1).
function saved(key) {
  const { text, picks } = draft(key);
  return toSaved(text, picks ?? {});
}

function buttons(sendLabel, send, cancel) {
  const row = el("div", "form-buttons");
  row.append(button("send", sendLabel, send));
  if (cancel) row.append(button("link", "Cancel", cancel));
  return row;
}

// The "New post" link, or its form when open.
export function newPost(topic) {
  if (!state.composing.has(topic.id)) {
    const open = () => {
      state.composing.add(topic.id);
      hooks.drawTopic(topic.id);
    };
    return button("send new-post", "New post", open);
  }
  const key = `post:${topic.id}`;
  const form = el("div", "composer");
  const send = () => {
    const { title, text } = draft(key);
    if (!title.trim()) return hooks.report("Give your post a title.");
    if (!text.trim()) return hooks.report("Write something first.");
    const out = saved(key);
    write(
      api.newPost(topic.id, title.trim(), out.text, out.mentions).then(() => {
        state.drafts.delete(key);
        state.composing.delete(topic.id);
      }),
    );
  };
  const cancel = () => {
    state.composing.delete(topic.id);
    hooks.drawTopic(topic.id);
  };
  form.append(titleBox(key), textBox(key, "Write your post…"));
  form.append(buttons("Post", send, cancel));
  return form;
}

// The comment box at the end of an open post.
export function comment(post) {
  const key = `comment:${post.id}`;
  const form = el("div", "composer");
  for (const quoteId of draft(key).quotes) form.append(quoteChip(post, key, quoteId));
  const send = () => {
    const { text, quotes } = draft(key);
    if (!text.trim()) return hooks.report("Write something first.");
    const out = saved(key);
    write(
      api.addComment(post.id, out.text, quotes, out.mentions).then(() => {
        state.drafts.delete(key);
      }),
    );
  };
  form.append(textBox(key, "Write a comment…", post.id), buttons("Comment", send, null));
  return form;
}

// Add a comment to the quotes of the comment you are writing.
export function addQuote(post, commentId) {
  const quotes = draft(`comment:${post.id}`).quotes;
  if (quotes.includes(commentId)) return;
  if (quotes.length >= MAX_QUOTES) {
    hooks.report(`A comment can quote at most ${MAX_QUOTES} others.`);
    return;
  }
  quotes.push(commentId);
  hooks.drawTopic(post.topic);
  const box = document.querySelector(`[data-field="comment:${CSS.escape(post.id)}:text"]`);
  if (box) box.focus();
}

function quoteChip(post, key, quoteId) {
  const chip = el("div", "quote-chip");
  const detail = state.details.get(post.id);
  const found = quoteId === post.id
    ? detail?.detail.item
    : detail?.comments.find((c) => c.id === quoteId);
  const text = quoteId === post.id ? detail?.detail.words : found?.words;
  const words = text ?? "";
  const name = found ? found.author_name : "a comment";
  const short = words.length > 60 ? `${words.slice(0, 60)}…` : words;
  chip.append(el("span", "quiet", `Quoting ${name}: ${short}`));
  const drop = () => {
    const quotes = draft(key).quotes;
    quotes.splice(quotes.indexOf(quoteId), 1);
    hooks.drawTopic(post.topic);
  };
  chip.append(button("link", "Remove", drop));
  return chip;
}

// Start editing your post or comment, with its words filled in. Each
// "@[n]" shows as a label again, like "@Sam".
export function startEdit(id, title, words, topicId, mentions) {
  const { text, picks } = toEditable(words, mentions);
  state.drafts.set(`edit:${id}`, { title: title ?? "", text, quotes: [], picks });
  state.editing.add(id);
  state.menus.delete(id);
  hooks.drawTopic(topicId);
}

// The edit form, in place of the words. Posts also edit their title.
export function edit(id, isPost, topicId, postId) {
  const key = `edit:${id}`;
  const form = el("div", "composer");
  if (isPost) form.append(titleBox(key));
  form.append(textBox(key, "Write…", postId));
  const stop = () => {
    state.editing.delete(id);
    state.drafts.delete(key);
  };
  const send = () => {
    const { title, text } = draft(key);
    if (isPost && !title.trim()) return hooks.report("Give your post a title.");
    if (!text.trim()) return hooks.report("Write something first.");
    const out = saved(key);
    write(api.edit(id, isPost ? title.trim() : null, out.text, out.mentions).then(stop));
  };
  const cancel = () => {
    stop();
    hooks.drawTopic(topicId);
  };
  form.append(buttons("Save", send, cancel));
  return form;
}
