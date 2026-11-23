// The app's start: open your first journal, draw it, and redraw when it
// changes. Journal picking and the other tabs come in later steps.

import * as api from "./api.js";
import { el } from "./dom.js";
import { hooks } from "./hooks.js";
import { sigil } from "./sigil.js";
import { CHOICES, toChoice, toSort } from "./sort.js";
import { loadAll, loadList, state } from "./state.js";
import { drawAll, setUp } from "./view.js";
import * as people from "./personpage.js";

const page = document.getElementById("page");
const name = document.getElementById("journal-name");
const sort = document.getElementById("sort");
const problem = document.getElementById("problem");

// Wait this long after a change, so a burst of sync is one redraw.
const SETTLE_MS = 300;
// A problem line goes away after this long.
const PROBLEM_MS = 8000;

let problemTimer = null;

function report(error) {
  problem.textContent = String(error);
  problem.hidden = false;
  clearTimeout(problemTimer);
  problemTimer = setTimeout(() => {
    problem.hidden = true;
  }, PROBLEM_MS);
}

async function start() {
  hooks.report = report;
  hooks.refresh = redraw;
  hooks.openPerson = (id) => openPerson(id).catch(report);
  hooks.closePerson = closePerson;
  setUp(page);
  people.setUp(page);
  const all = await api.journals();
  if (all.length === 0) {
    page.append(el("p", "quiet", "No journals yet. Make one with the CLI."));
    return;
  }
  const open = await api.openJournal(all[0].id);
  name.replaceChildren(sigil(open.sigil), el("span", "", open.name));
  await setUpSort();
  await loadAll();
  drawAll();
  await api.onJournalChanged(redrawSoon);
  stopLinks();
}

async function setUpSort() {
  for (const [value, label] of CHOICES) {
    const option = el("option", "", label);
    option.value = value;
    sort.append(option);
  }
  sort.value = toChoice(await api.sort());
  sort.addEventListener("change", () => {
    changeSort().catch(report);
  });
}

async function changeSort() {
  await api.setSort(toSort(sort.value));
  for (const topic of state.topics) {
    state.lists.delete(topic.id);
    await loadList(topic.id);
  }
  await drawCurrent();
}

let waiting = null;
let busy = false;

function redrawSoon() {
  clearTimeout(waiting);
  waiting = setTimeout(() => {
    redraw().catch(report);
  }, SETTLE_MS);
}

// Where you were in the topics, to come back to.
let topicsScroll = 0;

async function openPerson(id) {
  if (state.personId === null) topicsScroll = window.scrollY;
  state.personId = id;
  await people.loadPerson(id);
  people.drawPerson();
  window.scrollTo(0, 0);
}

function closePerson() {
  if (state.personId === null) return;
  state.personId = null;
  drawAll();
  window.scrollTo(0, topicsScroll);
}

// Draw whichever page is showing.
async function drawCurrent() {
  if (state.personId === null) {
    drawAll();
    return;
  }
  await people.loadPerson(state.personId);
  people.drawPerson();
}

// One redraw at a time; a change during one brings another after it.
async function redraw() {
  if (busy) {
    redrawSoon();
    return;
  }
  busy = true;
  try {
    await loadAll();
    await drawCurrent();
  } finally {
    busy = false;
  }
}

// Links in posts never open inside the app (SPEC §8). Hover shows where
// they go. Opening them in your browser comes later.
function stopLinks() {
  page.addEventListener("click", (event) => {
    if (event.target.closest("a")) event.preventDefault();
  });
}

start().catch(report);
