// An open post: its words, then its comments, oldest first.

import * as api from "./api.js";
import { button, el, setSafeHtml } from "./dom.js";
import { canReveal, noteText } from "./notes.js";
import { loadMoreComments, state } from "./state.js";
import { ago } from "./time.js";

export function postBody(post, redraw, act) {
  const body = el("div", "post-body");
  const found = state.details.get(post.id);
  if (!found) return body;
  const { detail, comments, more } = found;
  body.append(words(post.id, detail.html, detail.item.note, redraw, act));
  if (comments.length > 0) {
    const list = el("ol", "comments");
    for (const comment of comments) list.append(commentItem(comment, redraw, act));
    body.append(list);
  }
  if (more) {
    const next = () => act(loadMoreComments(post.id).then(redraw));
    body.append(button("more", "Show more comments", next));
  }
  return body;
}

function commentItem(comment, redraw, act) {
  const item = el("li", "comment");
  item.append(el("div", "meta", `${comment.author_name} · ${ago(comment.time)}`));
  for (const quoteId of comment.quotes) item.append(quote(quoteId, act));
  item.append(words(comment.id, comment.html, comment.note, redraw, act));
  return item;
}

// Shown words, or the note in their place with a way to see them anyway.
function words(id, html, note, redraw, act) {
  const box = el("div", "words");
  if (html !== null) {
    setSafeHtml(box, html);
    return box;
  }
  const revealed = state.revealed.get(id);
  box.append(el("p", "note", noteText(note)));
  if (revealed) {
    const shown = el("div", "revealed");
    setSafeHtml(shown, revealed.html);
    box.append(shown);
  } else if (canReveal(note)) {
    const show = async () => {
      state.revealed.set(id, await api.reveal(id));
      redraw();
    };
    box.append(button("link", "Show anyway", () => act(show())));
  }
  return box;
}

// A quoted comment, fetched once and kept (SPEC §5).
function quote(quoteId, act) {
  const box = el("blockquote", "quote");
  const fill = (comment) => {
    if (!comment) {
      box.append(el("p", "note", "[not found]"));
    } else if (comment.html === null) {
      box.append(el("p", "note", comment.note.status === "deleted" ? "[deleted]" : noteText(comment.note)));
    } else {
      box.append(el("div", "meta", `${comment.author_name} wrote`));
      const text = el("div", "words");
      setSafeHtml(text, comment.html);
      box.append(text);
    }
  };
  if (state.quotes.has(quoteId)) {
    fill(state.quotes.get(quoteId));
  } else {
    const load = api.comment(quoteId).then((comment) => {
      state.quotes.set(quoteId, comment);
      fill(comment);
    });
    act(load);
  }
  return box;
}
