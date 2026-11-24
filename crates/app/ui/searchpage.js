// The search page: shown posts and comments holding every word you type,
// in the open journal. Results update as you type.

import * as api from "./api.js";
import { button, el } from "./dom.js";
import { act, hooks } from "./hooks.js";
import { person } from "./sigil.js";
import { state } from "./state.js";
import { ago } from "./time.js";

// Wait this long after a key before searching, so typing stays smooth.
const TYPING_MS = 250;
// The daemon marks matched words between these two characters.
const START = "\u0002";
const END = "\u0003";

let page = null;
// { text, order, results, more } as last searched.
let shown = { text: "", order: "best", results: [], more: false };
let waiting = null;
// Each search gets a number; only the latest one's results are drawn.
let latest = 0;

export function setUp(pageNode) {
  page = pageNode;
}

export function drawSearch() {
  const view = el("div", "search-page");
  view.append(button("link back", "← Back", () => hooks.closeSearch()));
  const row = el("div", "search-row");
  const box = el("input", "title-box search-box");
  box.type = "search";
  box.placeholder = "Search this journal";
  box.value = shown.text;
  box.dataset.field = "search";
  box.addEventListener("input", () => {
    shown.text = box.value;
    clearTimeout(waiting);
    waiting = setTimeout(() => act(run()), TYPING_MS);
  });
  const order = el("select");
  for (const [value, label] of [["best", "Best match"], ["newest", "Newest"]]) {
    const option = el("option", "", label);
    option.value = value;
    order.append(option);
  }
  order.value = shown.order;
  order.addEventListener("change", () => {
    shown.order = order.value;
    act(run());
  });
  row.append(box, order);
  view.append(row);
  view.append(results());
  page.replaceChildren(view);
  box.focus();
  box.setSelectionRange(box.value.length, box.value.length);
}

function results() {
  const list = el("div", "search-results");
  if (shown.text.trim() && shown.results.length === 0) {
    list.append(el("p", "quiet", "Nothing found. Hidden and removed words are never searched."));
  }
  for (const found of shown.results) list.append(resultRow(found));
  if (shown.more) list.append(button("more", "Show more results", () => act(more())));
  return list;
}

function resultRow(found) {
  const open = () => act(hooks.showPost({ id: found.post, topic: found.topic }, found.is_comment ? found.id : null));
  const row = button("search-result", "", open);
  const title = found.title || "A hidden post";
  row.append(el("span", "result-title", found.is_comment ? `Comment on “${title}”` : title));
  row.append(snippet(found.snippet));
  const meta = el("span", "meta");
  const topic = state.topics.find((t) => t.id === found.topic);
  meta.append(person(found.author, found.author_name, found.author_sigil, false));
  meta.append(` · ${topic ? topic.title : ""} · ${ago(found.time)}`);
  row.append(meta);
  return row;
}

// The snippet, with matched words marked. Built from text pieces, never
// HTML, so nothing in the words can become part of the page.
function snippet(text) {
  const line = el("span", "snippet");
  let marked = false;
  for (const piece of text.split(new RegExp(`[${START}${END}]`))) {
    if (piece) line.append(marked ? el("mark", "", piece) : document.createTextNode(piece));
    marked = !marked;
  }
  return line;
}

async function run() {
  const mine = ++latest;
  const text = shown.text;
  if (!text.trim()) {
    shown.results = [];
    shown.more = false;
    return redraw();
  }
  const found = await api.search(text, shown.order, 0);
  if (mine !== latest) return;
  shown.results = found.results;
  shown.more = found.more;
  redraw();
}

async function more() {
  const found = await api.search(shown.text, shown.order, shown.results.length);
  shown.results.push(...found.results);
  shown.more = found.more;
  redraw();
}

// Redraw only the results, so the search box keeps your cursor.
function redraw() {
  const old = page.querySelector(".search-results");
  if (old) old.replaceWith(results());
}

// Forget the last search, as when switching journals.
export function clearSearch() {
  shown = { text: "", order: shown.order, results: [], more: false };
}
