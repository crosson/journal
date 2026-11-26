// Journals you put away (SPEC §12.2): still on this computer, but off
// your list and not syncing. Bring one back to see and sync it again.

import * as api from "./api.js";
import { button, el } from "./dom.js";
import { act, hooks } from "./hooks.js";
import { sigil } from "./sigil.js";

let page = null;
let hidden = [];

export function setUp(pageNode) {
  page = pageNode;
}

export async function loadPutAway() {
  hidden = await api.putAwayJournals();
}

export function drawPutAway() {
  const view = el("div", "notice-page info-page");
  view.append(button("link back", "← Back", () => hooks.closePutAway()));
  view.append(el("h1", "", "Put away journals"));
  view.append(el("p", "quiet hint", "These are still on this computer, but they don't sync. Bring one back to see it in your list again."));
  if (hidden.length === 0) view.append(el("p", "quiet", "None right now."));
  for (const journal of hidden) view.append(journalRow(journal));
  page.replaceChildren(view);
}

function journalRow(journal) {
  const row = el("div", "manage-row");
  const words = el("div", "manage-words");
  words.append(sigil(journal.sigil), " ", journal.name);
  const buttons = el("div", "form-buttons");
  buttons.append(button("link", "Bring back", () => act(bringBack(journal))));
  row.append(words, buttons);
  return row;
}

async function bringBack(journal) {
  await api.bringBackJournal(journal.id);
  hooks.report(`“${journal.name}” is back in your list.`);
  await loadPutAway();
  drawPutAway();
}
