// Mentions (SPEC §12.1). You type "@", pick someone, and the box shows a
// label like "@Sam". The draft remembers who each label means. On send,
// each label becomes "@[n]" and the person's ID goes in the list. The
// label is never saved: it may be your private petname.

import * as api from "./api.js";
import { el } from "./dom.js";
import { act } from "./hooks.js";
import { nameFor, person, sigil } from "./sigil.js";
import { draft } from "./state.js";

const MAX_MENTIONS = 10;
// Wait this long after a key before asking, so fast typing asks once.
const WAIT_MS = 60;

// --- Turning labels into placeholders and back ---

// The labels in `picks` that are still in the text, longest first, so
// "@Sam (2)" wins over "@Sam".
function labelPattern(picks) {
  const labels = Object.keys(picks).sort((a, b) => b.length - a.length);
  if (labels.length === 0) return null;
  const escaped = labels.map((label) => label.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"));
  return new RegExp(`(${escaped.join("|")})(?![\\p{L}\\p{N}_])`, "gu");
}

// What to send: the text with "@[n]" in place of each label, and the IDs.
export function toSaved(text, picks) {
  const pattern = labelPattern(picks);
  if (!pattern) return { text, mentions: [] };
  const mentions = [];
  const saved = text.replace(pattern, (label) => {
    const id = picks[label];
    if (!mentions.includes(id)) mentions.push(id);
    return `@[${mentions.indexOf(id) + 1}]`;
  });
  return { text: saved, mentions };
}

// For editing: "@[n]" back into labels, and the picks they stand for.
export function toEditable(text, mentions) {
  const picks = {};
  const shown = (text ?? "").replace(/@\[(\d{1,2})\]/g, (whole, n) => {
    const found = (mentions ?? [])[Number(n) - 1];
    if (!found) return whole;
    const label = labelFor(picks, found.id, found.name);
    picks[label] = found.id;
    return label;
  });
  return { text: shown, picks };
}

// "@" and your name for them. Two people never share a label.
function labelFor(picks, id, name) {
  const base = `@${nameFor(id, name)}`;
  let label = base;
  for (let n = 2; picks[label] && picks[label] !== id; n += 1) label = `${base} (${n})`;
  return label;
}

function usedCount(key) {
  const { text, picks } = draft(key);
  return toSaved(text, picks).mentions.length;
}

// --- Showing mentions in posts ---

// Fill each marker the daemon left with the person, by your name for them.
export function fillMentions(box, mentions) {
  for (const mark of box.querySelectorAll("span.mention")) {
    const found = (mentions ?? [])[Number(mark.dataset.mention) - 1];
    if (found) {
      mark.replaceChildren(person(found.id, found.name, found.sigil));
    } else {
      mark.replaceWith(`@[${mark.dataset.mention}]`);
    }
  }
}

// --- The picker ---

// Watch a text box for "@" and offer people. `postId` puts people in that
// post first.
export function attachPicker(box, key, postId) {
  const list = el("ul", "mention-list");
  list.setAttribute("role", "listbox");
  list.hidden = true;
  const picker = { box, key, postId, list, found: [], active: 0, at: null, timer: null, asked: 0 };
  box.addEventListener("input", () => look(picker));
  box.addEventListener("click", () => look(picker));
  box.addEventListener("blur", () => close(picker));
  box.addEventListener("keydown", (event) => onKey(picker, event));
  return list;
}

// The "@word" just before the cursor, if any.
function typedAt(box) {
  if (box.selectionStart !== box.selectionEnd) return null;
  const before = box.value.slice(0, box.selectionStart);
  const match = /(^|[\s(])@([^\s@[\]]{0,30})$/u.exec(before);
  if (!match) return null;
  return { start: box.selectionStart - match[2].length - 1, query: match[2] };
}

function look(picker) {
  picker.at = typedAt(picker.box);
  clearTimeout(picker.timer);
  if (!picker.at) return close(picker);
  if (usedCount(picker.key) >= MAX_MENTIONS) {
    picker.found = [];
    return show(picker, `You can mention up to ${MAX_MENTIONS} people.`);
  }
  picker.timer = setTimeout(() => act(ask(picker)), WAIT_MS);
}

async function ask(picker) {
  const asked = ++picker.asked;
  const found = await api.findMembers(picker.at.query, picker.postId ?? null);
  // A newer key was pressed while we waited; its answer wins.
  if (asked !== picker.asked || !picker.at) return;
  picker.found = found;
  picker.active = 0;
  show(picker, found.length ? "" : "No member by that name.");
}

function show(picker, message) {
  const { list } = picker;
  list.replaceChildren();
  picker.found.forEach((found, i) => {
    const item = el("li", i === picker.active ? "on" : "");
    item.setAttribute("role", "option");
    item.setAttribute("aria-selected", String(i === picker.active));
    const name = nameFor(found.id, found.name);
    item.append(sigil(found.sigil), el("span", "", name));
    if (name !== found.name) item.append(el("span", "why", found.name));
    // Pick before the box loses focus, or blur would close the list first.
    item.addEventListener("mousedown", (event) => {
      event.preventDefault();
      pick(picker, found);
    });
    list.append(item);
  });
  if (message) list.append(el("li", "foot", message));
  else list.append(el("li", "foot", "↑↓ to choose · Enter to pick · Esc to close"));
  place(picker);
  list.hidden = false;
}

function close(picker) {
  clearTimeout(picker.timer);
  picker.asked += 1;
  picker.list.hidden = true;
}

function onKey(picker, event) {
  if (picker.list.hidden) return;
  const count = picker.found.length;
  if (event.key === "Escape") {
    close(picker);
  } else if (count === 0) {
    return;
  } else if (event.key === "ArrowDown") {
    picker.active = (picker.active + 1) % count;
    show(picker, "");
  } else if (event.key === "ArrowUp") {
    picker.active = (picker.active - 1 + count) % count;
    show(picker, "");
  } else if (event.key === "Enter" || event.key === "Tab") {
    pick(picker, picker.found[picker.active]);
  } else {
    return;
  }
  event.preventDefault();
}

function pick(picker, found) {
  const { box, key, at } = picker;
  const mine = draft(key);
  mine.picks ??= {};
  const label = labelFor(mine.picks, found.id, found.name);
  mine.picks[label] = found.id;
  const after = box.value.slice(box.selectionStart);
  const space = after.startsWith(" ") ? "" : " ";
  box.value = box.value.slice(0, at.start) + label + space + after;
  const cursor = at.start + label.length + space.length;
  box.setSelectionRange(cursor, cursor);
  mine.text = box.value;
  close(picker);
  box.focus();
}

// Just under the "@", found with a hidden copy of the box's text.
function place(picker) {
  const { box, list, at } = picker;
  const style = getComputedStyle(box);
  const copy = el("div", "mention-measure");
  copy.style.width = `${box.clientWidth}px`;
  copy.style.font = style.font;
  copy.style.padding = style.padding;
  copy.style.lineHeight = style.lineHeight;
  copy.textContent = box.value.slice(0, at.start);
  const mark = el("span", "", "@");
  copy.append(mark);
  box.parentElement.append(copy);
  const line = parseFloat(style.lineHeight) || 20;
  list.style.top = `${box.offsetTop + mark.offsetTop - box.scrollTop + line + 4}px`;
  list.style.left = `${box.offsetLeft + Math.min(mark.offsetLeft, Math.max(0, box.clientWidth - 260))}px`;
  copy.remove();
}
