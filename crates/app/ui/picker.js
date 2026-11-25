// The journal picker: the journal's name in the top bar opens a list of
// all your journals, each with its sigil and what's new there.

import * as api from "./api.js";
import { button, el } from "./dom.js";
import { act, hooks } from "./hooks.js";
import { sigil } from "./sigil.js";
import { isMod } from "./state.js";

let list = null;

function close() {
  list?.remove();
  list = null;
}

// The name button for the top bar. `open(id)` switches journals.
export function makePicker(open) {
  const name = button("journal-picker", "", () => act(toggle(name, open)));
  name.setAttribute("aria-haspopup", "true");
  return name;
}

// An archived journal's name says so, so the live volume has the plain name.
export function shownName(journal) {
  return journal.archived ? `${journal.name} (Archived)` : journal.name;
}

// Show this journal on the button.
export function showCurrent(name, journal) {
  name.replaceChildren(sigil(journal.sigil), el("span", "", shownName(journal)), el("span", "caret", "▾"));
  name.dataset.current = journal.id;
}

async function toggle(name, open) {
  if (list) return close();
  const journals = await api.journals();
  const hidden = await api.putAwayJournals();
  list = el("div", "journal-list");
  list.setAttribute("role", "menu");
  for (const journal of journals) {
    const here = journal.id === name.dataset.current;
    const row = button(here ? "journal-row here" : "journal-row", "", () => {
      close();
      if (!here) act(open(journal.id));
    });
    row.setAttribute("role", "menuitem");
    row.append(sigil(journal.sigil), el("span", "journal-name", shownName(journal)));
    if (journal.unseen > 0) row.append(el("span", "journal-new", String(journal.unseen)));
    list.append(row);
  }
  const current = journals.find((journal) => journal.id === name.dataset.current);
  if (current) {
    const about = button("journal-row start first", "", () => {
      close();
      hooks.openInfo();
    });
    about.append(el("span", "journal-name", `About ${shownName(current)}…`));
    list.append(about);
    if (isMod()) {
      const manage = button("journal-row start", "", () => {
        close();
        hooks.openManage();
      });
      manage.append(el("span", "journal-name", `Manage ${shownName(current)}…`));
      list.append(manage);
    }
  }
  const start = button(current ? "journal-row start" : "journal-row start first", "", () => {
    close();
    hooks.startJournal();
  });
  start.append(el("span", "journal-name", "Start a journal…"));
  list.append(start);
  const join = button("journal-row start", "", () => {
    close();
    hooks.joinJournal();
  });
  join.append(el("span", "journal-name", "Join a journal…"));
  list.append(join);
  if (current) {
    const fork = button("journal-row start", "", () => {
      close();
      hooks.forkJournal(current);
    });
    fork.append(el("span", "journal-name", `Fork ${shownName(current)}…`));
    list.append(fork);
  }
  if (hidden.length > 0) {
    const shelf = button("journal-row start", "", () => {
      close();
      hooks.openPutAway();
    });
    shelf.append(el("span", "journal-name", `Put away journals (${hidden.length})…`));
    list.append(shelf);
  }
  const bar = name.closest("header");
  bar.append(list);
  list.querySelector("button")?.focus();
}

document.addEventListener("mousedown", (event) => {
  if (list && !list.contains(event.target) && !event.target.closest(".journal-picker")) close();
});
document.addEventListener("keydown", (event) => {
  if (event.key === "Escape") close();
});
