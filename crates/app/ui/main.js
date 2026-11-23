// The app's start. For now: open your first journal and list its topics.
// The reading screens come next.

import * as api from "./api.js";
import { clear, el } from "./dom.js";

const page = document.getElementById("page");
const name = document.getElementById("journal-name");

async function start() {
  const all = await api.journals();
  if (all.length === 0) {
    page.append(el("p", "quiet", "No journals yet. Make one with the CLI."));
    return;
  }
  const open = await api.openJournal(all[0].id);
  name.textContent = open.name;
  await showTopics();
  api.onJournalChanged(() => showTopics());
}

async function showTopics() {
  const list = await api.topics();
  clear(page);
  for (const topic of list) {
    page.append(el("h2", "", topic.title));
  }
}

start().catch((error) => {
  page.append(el("p", "quiet", String(error)));
});
