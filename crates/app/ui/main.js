// The app's start: open your first journal, draw it, and redraw when it
// changes. Journal picking and the other tabs come in later steps.

import * as api from "./api.js";
import { el } from "./dom.js";
import { hooks } from "./hooks.js";
import { CHOICES, toChoice, toSort } from "./sort.js";
import { loadAll, loadList, resetJournal, state } from "./state.js";
import { makePicker, showCurrent } from "./picker.js";
import { drawAll, setUp } from "./view.js";
import * as people from "./personpage.js";
import * as bells from "./noticepage.js";
import { makeBell, setCount } from "./bell.js";
import { button } from "./dom.js";
import * as setup from "./setuppage.js";
import * as create from "./createpage.js";
import * as joining from "./joinpage.js";
import * as forking from "./forkpage.js";
import * as finder from "./searchpage.js";
import * as waits from "./waitingpage.js";
import * as about from "./infopage.js";
import * as manage from "./managepage.js";
import * as putAway from "./putawaypage.js";
import { searchButton } from "./bell.js";
import { setOpening, startStatus } from "./statusbar.js";
import { sigil } from "./sigil.js";
import { needsRenewing } from "./yourpage.js";
import { watchLinks } from "./links.js";
import { applySavedTheme } from "./theme.js";
import { cancelAllImageLoads } from "./post.js";

applySavedTheme();

const page = document.getElementById("page");
const name = document.getElementById("journal-name");
const picker = makePicker((id) => openJournal(id));
const sort = document.getElementById("sort");
const problem = document.getElementById("problem");
const away = document.getElementById("away");
const seedWarning = document.getElementById("seed-warning");
const bell = makeBell();
const waitingNode = waits.waitingButton();
const renewWarning = document.getElementById("renew-warning");
const adminWarning = document.getElementById("admin-warning");
const archivedNote = document.getElementById("archived-note");
const youButton = button("you-button", "", () => {
  if (state.you) hooks.openPerson(state.you.id);
});
youButton.setAttribute("aria-label", "You");
youButton.title = "You";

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

// Once, at start: connect the pages, then open.
async function start() {
  startStatus();
  hooks.report = report;
  hooks.refresh = redraw;
  hooks.openPerson = (id) => openPerson(id).catch(report);
  hooks.closePerson = closePage;
  hooks.openNotices = () => openNotices().catch(report);
  hooks.closeNotices = closePage;
  setUp(page);
  people.setUp(page);
  bells.setUp(page);
  setup.setUp(page);
  create.setUp(page);
  joining.setUp(page);
  forking.setUp(page);
  finder.setUp(page);
  waits.setUp(page);
  about.setUp(page);
  manage.setUp(page);
  putAway.setUp(page);
  hooks.openManage = () => openManage().catch(report);
  hooks.refreshManage = () => manage.drawManage(currentJournal);
  hooks.closeManage = closePage;
  hooks.openInfo = () => openInfo().catch(report);
  hooks.closeInfo = closePage;
  hooks.openWaiting = () => openWaiting().catch(report);
  hooks.closeWaiting = closePage;
  hooks.openSearch = openSearch;
  hooks.closeSearch = closePage;
  hooks.forkJournal = (parent) => forkJournal(parent).catch(report);
  hooks.startJournal = startJournal;
  hooks.joinJournal = joinJournal;
  hooks.openJournal = openJournal;
  hooks.openPutAway = () => openPutAway().catch(report);
  hooks.closePutAway = closePage;
  document.getElementById("bar-right").prepend(waitingNode, searchButton(), bell);
  document.getElementById("bar-right").append(youButton);
  await begin();
}

// Set up your seed if there is none yet, then open your first journal.
async function begin() {
  const seed = await api.seedState();
  if (seed === "none") {
    setOpening(false);
    setup.startSetup(() => begin().catch(report));
    return;
  }
  if (seed === "plain") offerProtect();
  const all = await api.journals();
  if (all.length === 0) {
    setOpening(false);
    drawEmpty(seed);
    return;
  }
  const start = all.find((journal) => journal.last) ?? all[0];
  await openJournal(start.id);
}

// The journal open now: { id, name, sigil }.
let currentJournal = null;

let wired = false;

// The first time a journal opens: the picker, sort, and change alerts.
async function wireUp() {
  if (wired) return;
  wired = true;
  setUpSort();
  name.replaceChildren(picker);
  await api.onJournalChanged(redrawSoon);
  watchLinks(page);
}

// Start a journal; open it when done, or go back if you cancel.
function startJournal() {
  setup.hideWords();
  create.startCreate(
    (id) => openJournal(id),
    () => {
      if (state.you === null) begin().catch(report);
      else drawAll();
    },
  );
}

// Join a journal; open it when in, or go back if you cancel.
function joinJournal() {
  setup.hideWords();
  joining.startJoin(
    (id) => openJournal(id),
    () => {
      if (state.you === null) begin().catch(report);
      else drawAll();
    },
  );
}

// Fork the open journal; open the fork when done, or go back.
async function forkJournal(parent) {
  setup.hideWords();
  await forking.startFork(parent, (id) => openJournal(id), () => drawAll());
}

// Open a journal: forget the one before, then load and draw this one.
async function openJournal(id) {
  setOpening(true);
  try {
    cancelAllImageLoads();
    await wireUp();
    const open = await api.openJournal(id);
    currentJournal = open;
    resetJournal();
    state.imagesOff = localStorage.getItem(`jrnl-images-off:${id}`) === "true";
    state.imagesAuto = localStorage.getItem(`jrnl-images-auto:${id}`) === "true";
    finder.clearSearch();
    away.hidden = true;
    showCurrent(picker, open);
    document.getElementById("bar-right").hidden = false;
    sort.value = toChoice(await api.sort());
    await loadAll();
    drawAll();
    window.scrollTo(0, 0);
    await waits.loadWaiting(waitingNode);
    drawYouButton();
  } catch (error) {
    drawCantOpen(error);
    throw error;
  } finally {
    setOpening(false);
  }
  await showAway();
  await warnIfRenewing();
  await warnIfNoAdmins();
}

// An archived journal is read-only for good; say where it went (SPEC §7.2).
async function noteIfArchived(info) {
  archivedNote.hidden = true;
  currentJournal.archived = info.archived;
  showCurrent(picker, currentJournal);
  if (!info.archived) return;
  archivedNote.replaceChildren("This journal is archived and read-only. ");
  if (info.continues_in) {
    const here = (await api.journals()).find((j) => j.id === info.continues_in);
    if (here) {
      archivedNote.append(button("link", `Go to ${here.name}`, () => openJournal(here.id).catch(report)));
    } else {
      archivedNote.append("It continues in a new volume. ");
      const join = async () => {
        const joined = await api.joinVolume();
        await openJournal(joined.id);
      };
      archivedNote.append(button("link", "Join the new volume", () => join().catch(report)));
    }
  }
  archivedNote.hidden = false;
}

// After 6 months with nothing from any admin, say so, with a way out
// (SPEC §7.4). Times are claims, so this only ever shows a note.
const NO_ADMINS_MS = 182 * 24 * 60 * 60 * 1000;

async function warnIfNoAdmins() {
  adminWarning.hidden = true;
  const info = await api.journalInfo();
  await noteIfArchived(info);
  const admins = info.staff.filter((m) => m.role === "admin").length;
  const quiet = info.last_admin_activity === null
    || Date.now() - info.last_admin_activity > NO_ADMINS_MS;
  if (info.archived || (admins > 0 && !quiet)) return;
  adminWarning.replaceChildren("This journal has no active admins. ");
  adminWarning.append(button("link", "Start a fork", () => hooks.forkJournal(currentJournal)));
  adminWarning.hidden = false;
}

// Your sigil in the bar opens your own page.
function drawYouButton() {
  youButton.replaceChildren();
  youButton.hidden = !state.you;
  if (state.you) youButton.append(sigil(state.you.sigil));
}

// This computer's cert here runs out soon (SPEC §4.4): say so once.
async function warnIfRenewing() {
  renewWarning.hidden = true;
  if (!state.you || !state.you.member) return;
  const devices = await api.devices();
  if (!needsRenewing(devices)) return;
  renewWarning.replaceChildren("This computer's key for this journal runs out soon. ");
  renewWarning.append(button("link", "Renew it", () => hooks.openPerson(state.you.id)));
  renewWarning.hidden = false;
}

function setUpSort() {
  for (const [value, label] of CHOICES) {
    const option = el("option", "", label);
    option.value = value;
    sort.append(option);
  }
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

function onTopics() {
  return (
    state.personId === null &&
    !state.noticesOpen &&
    !state.searchOpen &&
    !state.waitingOpen &&
    !state.infoOpen &&
    !state.putAwayOpen &&
    !state.manageOpen
  );
}

// Leave whatever page is showing, keeping your place in the topics.
function leavePage() {
  if (onTopics()) topicsScroll = window.scrollY;
  state.setupOpen = false;
  state.searchOpen = false;
  state.personId = null;
  state.noticesOpen = false;
  state.waitingOpen = false;
  state.infoOpen = false;
  state.manageOpen = false;
  state.putAwayOpen = false;
}

// Show the search page; your last search is still there.
function openSearch() {
  leavePage();
  state.searchOpen = true;
  finder.drawSearch();
  window.scrollTo(0, 0);
}

async function openPerson(id) {
  leavePage();
  state.personId = id;
  await people.loadPerson(id);
  people.drawPerson();
  window.scrollTo(0, 0);
}

// Show your notices. Looking at them marks them seen; the new ones keep
// their dot until you leave.
async function openNotices() {
  leavePage();
  state.noticesOpen = true;
  away.hidden = true;
  await bells.loadNotices();
  bells.drawNotices();
  window.scrollTo(0, 0);
  await api.markNoticesSeen();
  setCount(bell, 0);
}

// Show what waits for a mod.
async function openWaiting() {
  leavePage();
  state.waitingOpen = true;
  away.hidden = true;
  await waits.loadWaiting(waitingNode);
  waits.drawWaiting();
  window.scrollTo(0, 0);
}

// The open journal's info page.
async function openInfo() {
  if (!currentJournal) return;
  leavePage();
  state.infoOpen = true;
  away.hidden = true;
  await about.loadInfo(currentJournal);
  about.drawInfo();
  window.scrollTo(0, 0);
}

// The journals you put away, each with a way to bring it back.
async function openPutAway() {
  leavePage();
  state.putAwayOpen = true;
  away.hidden = true;
  await putAway.loadPutAway();
  putAway.drawPutAway();
  window.scrollTo(0, 0);
}

// The page for running the journal, for admins and mods.
async function openManage() {
  if (!currentJournal) return;
  leavePage();
  state.manageOpen = true;
  away.hidden = true;
  await manage.loadManage(currentJournal);
  manage.drawManage(currentJournal);
  window.scrollTo(0, 0);
}

// Back to the topics from a person's page or your notices.
function closePage() {
  setup.hideWords();
  if (onTopics()) return;
  state.personId = null;
  state.noticesOpen = false;
  state.searchOpen = false;
  state.waitingOpen = false;
  state.infoOpen = false;
  state.manageOpen = false;
  state.putAwayOpen = false;
  drawAll();
  window.scrollTo(0, topicsScroll);
}

// Draw whichever page is showing, and the number on the bell.
async function drawCurrent() {
  const found = await api.notices();
  setCount(bell, state.noticesOpen ? 0 : found.unseen);
  await waits.loadWaiting(waitingNode);
  if (state.setupOpen || state.searchOpen) {
    // Leave a setup or search page alone; it redraws itself.
  } else if (state.waitingOpen) {
    waits.drawWaiting();
  } else if (state.manageOpen) {
    // What you type is kept, but a redraw would take the cursor away.
    if (!typingHere()) {
      await manage.loadManage(currentJournal);
      manage.drawManage(currentJournal);
    }
  } else if (state.infoOpen) {
    await about.loadInfo(currentJournal);
    about.drawInfo();
  } else if (state.putAwayOpen) {
    await putAway.loadPutAway();
    putAway.drawPutAway();
  } else if (state.noticesOpen) {
    await bells.loadNotices();
    bells.drawNotices();
    await api.markNoticesSeen();
  } else if (typingHere()) {
    // Don't wipe what you're typing; the next change will catch up.
  } else if (state.personId !== null) {
    await people.loadPerson(state.personId);
    people.drawPerson();
  } else {
    drawAll();
  }
}

// A text box on a person's page has the cursor. The topics keep what you
// type in drafts, so they may redraw; other pages may not.
function typingHere() {
  const active = document.activeElement;
  const typing = active && (active.tagName === "INPUT" || active.tagName === "TEXTAREA");
  return Boolean(typing) && page.contains(active) && !onTopics();
}

// The journal would not open: say so in the page, not only for a moment.
function drawCantOpen(error) {
  picker.replaceChildren(el("span", "", "Pick a journal"), el("span", "caret", "▾"));
  delete picker.dataset.current;
  const view = el("div", "setup-page");
  view.append(el("h1", "", "This journal didn't open"));
  view.append(el("p", "", String(error)));
  view.append(el("p", "quiet", "If the testing tool or another copy of the app has it open, close that, then restart the app. Other journals may still open from the list at the top."));
  page.replaceChildren(view);
}

// No journals yet: your keys are ready, and safe; say so.
function drawEmpty(seed) {
  const view = el("div", "setup-page");
  view.append(el("h1", "", "No journals yet"));
  const keys = seed === "sealed"
    ? "Your keys are ready and locked with your passphrase."
    : "Your keys are ready. Lock them with a passphrase, above.";
  view.append(el("p", "", keys));
  if (seed === "sealed") {
    const row = el("div", "form-buttons");
    row.append(
      button("send", "Start a journal", () => startJournal()),
      button("send", "Join a journal", () => joinJournal()),
    );
    view.append(row);
  }
  if (seed === "sealed") view.append(setup.backupBox(() => drawEmpty(seed)));
  page.replaceChildren(view);
}

// The CLI's seed has no lock; offer one (SPEC §4.1).
function offerProtect() {
  seedWarning.replaceChildren("Your seed is stored without a passphrase. ");
  const lock = () => {
    seedWarning.hidden = true;
    setup.startProtect(() => closeAfterSetup());
  };
  seedWarning.append(button("link", "Lock it", lock));
  seedWarning.hidden = false;
}

// After protecting the seed, back to the topics.
function closeAfterSetup() {
  // With no journal open yet, the empty screen is what shows.
  if (state.you === null) drawEmpty("sealed");
  else drawAll();
}

// On opening the app: what came while you were away (SPEC §12.1).
async function showAway() {
  const found = await api.notices();
  setCount(bell, found.unseen);
  const summary = bells.awaySummary(found.notices);
  if (!summary) return;
  away.replaceChildren(`While you were away: ${summary}. `);
  away.append(button("link", "See them", () => hooks.openNotices()));
  away.hidden = false;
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
    // The journal may have turned images off since the last load.
    if (!state.imagesAllowed) cancelAllImageLoads();
    await drawCurrent();
  } finally {
    busy = false;
  }
}

// Links in posts never open inside the app (SPEC §8). Hover shows where
// they go. Opening them in your browser comes later.

start().catch((error) => {
  setOpening(false);
  report(error);
});
