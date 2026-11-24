// Fork this journal (SPEC §7.1, §7.4): a new journal with the same members
// and history, and fresh admins. You keep your identity from here.

import * as api from "./api.js";
import { button, el } from "./dom.js";
import { act, hooks } from "./hooks.js";
import { copyText } from "./setuppage.js";
import { person, sigil } from "./sigil.js";
import { state } from "./state.js";

let page = null;
let plan = null;
let members = [];
let after = null;

export function setUp(pageNode) {
  page = pageNode;
}

// Fork the open journal. `opened(id)` opens the fork; `cancel()` goes back.
export async function startFork(parent, opened, cancel) {
  state.setupOpen = true;
  members = (await api.members()).filter((m) => m.id !== state.you?.id);
  plan = {
    parent,
    name: parent.name,
    private: Boolean(state.you?.journal_private),
    coAdmins: new Set(),
    keepMods: false,
  };
  after = { opened, cancel };
  draw();
}

function draw() {
  const view = el("div", "setup-page create-page");
  view.append(el("h1", "", `Fork ${plan.parent.name}`));
  view.append(el("p", "", "A fork is a new journal with the same members, topics, and posts so far. From now on the two go separate ways. You stay in both."));
  view.append(...nameSection(), ...visibilitySection(), ...adminSection(), ...modSection());
  view.append(el("p", "quiet hint", "Its settings, like who can join and how new members start, are copied from this journal."));
  const row = el("div", "form-buttons");
  row.append(button("send", "Start fork", () => act(makeFork())), button("link", "Cancel", cancel));
  view.append(row);
  page.replaceChildren(view);
}

function nameSection() {
  const box = el("input", "title-box");
  box.maxLength = 64;
  box.value = plan.name;
  box.addEventListener("input", () => {
    plan.name = box.value;
  });
  return [el("h2", "", "Name"), box];
}

function visibilitySection() {
  if (state.you?.journal_private) {
    return [el("h2", "", "Who can read it"), el("p", "quiet hint", "Private, like this journal: a fork of a private journal stays private.")];
  }
  const pick = el("input");
  pick.type = "checkbox";
  pick.checked = plan.private;
  pick.addEventListener("change", () => {
    plan.private = pick.checked;
  });
  const row = el("label", "choice");
  row.append(pick, el("span", "", "Make the fork private: only members can read it"));
  return [
    el("h2", "", "Who can read it"),
    row,
    el("p", "quiet hint", "What this journal already shared stays shared; making the fork private can't take it back."),
  ];
}

function adminSection() {
  const parts = [
    el("h2", "", "Admins"),
    el("p", "quiet hint", "You'll be an admin. Pick at least one more, so losing one key can't lock everyone out."),
  ];
  const list = el("div", "choices member-picks");
  for (const member of members) {
    const pick = el("input");
    pick.type = "checkbox";
    pick.checked = plan.coAdmins.has(member.id);
    pick.addEventListener("change", () => {
      if (pick.checked) plan.coAdmins.add(member.id);
      else plan.coAdmins.delete(member.id);
    });
    const row = el("label", "choice");
    const who = el("span");
    who.append(person(member.id, member.name, member.sigil, false));
    if (member.role) who.append(el("span", "quiet", ` · ${member.role}`));
    row.append(pick, who);
    list.append(row);
  }
  if (members.length === 0) list.append(el("p", "quiet", "No one else is here yet."));
  parts.push(list);
  return parts;
}

function modSection() {
  const pick = el("input");
  pick.type = "checkbox";
  pick.checked = plan.keepMods;
  pick.addEventListener("change", () => {
    plan.keepMods = pick.checked;
  });
  const row = el("label", "choice");
  row.append(pick, el("span", "", "Keep this journal's mods as mods"));
  return [el("h2", "", "Mods"), row];
}

async function makeFork() {
  if (!plan.name.trim()) return hooks.report("Give the fork a name.");
  const forked = await api.forkJournal(
    plan.parent.id,
    plan.name,
    plan.private,
    [...plan.coAdmins],
    plan.keepMods,
  );
  drawDone(forked);
}

function drawDone(forked) {
  const view = el("div", "setup-page");
  const head = el("div", "person-head");
  head.append(sigil(forked.journal.sigil, "big"), el("h1", "", forked.journal.name));
  view.append(head);
  if (forked.link) {
    view.append(el("p", "", "Your fork is ready. Members of the old journal join with this link; they need no invite."));
    view.append(el("p", "seed-words", forked.link));
    const copied = "Copied. Share it where its members will see it.";
    view.append(button("link", "Copy link", () => act(copyText(forked.link, copied))));
  } else {
    view.append(el("p", "", "Your fork is ready."));
  }
  const open = () => {
    finish();
    act(after.opened(forked.journal.id));
  };
  view.append(button("send", "Open it", open));
  page.replaceChildren(view);
}

function cancel() {
  finish();
  after.cancel();
}

function finish() {
  plan = null;
  state.setupOpen = false;
}
