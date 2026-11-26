// Running the journal, for admins and mods. Each section shows only what
// your role may do; core checks again when the entry is judged.

import * as api from "./api.js";
import { button, el } from "./dom.js";
import { act, hooks } from "./hooks.js";
import { adminsSection, approvalsNeeded, loadAdmins } from "./adminsection.js";
import { personTools } from "./peopletools.js";
import { shownName } from "./picker.js";
import { resetSettings, settingsSection } from "./settingsform.js";
import { loadVolumes, volumeSection } from "./volumesection.js";
import { nameFor, person } from "./sigil.js";
import { isAdmin, isMod, state } from "./state.js";
import { keepFocus } from "./view.js";

let page = null;
// Topic ids being edited, and what you typed: id -> { title, description }.
const editing = new Map();
// The new topic form, as typed.
const fresh = { title: "", description: "", modsOnly: false };
// Everyone in the journal, admins and mods first, as last loaded.
let members = [];
// What you typed to find a member.
let finding = "";
// Plain members shown at once; type to find others.
const SHOWN_MEMBERS = 20;

export function setUp(pageNode) {
  page = pageNode;
}

// The journal's info, for its settings.
let info = null;
// Which journal the typed settings belong to.
let shownFor = null;

export async function loadManage(journal) {
  members = await api.members();
  info = await api.journalInfo();
  if (isAdmin()) {
    await loadAdmins();
    await loadVolumes();
  }
  if (shownFor !== journal.id) resetSettings();
  shownFor = journal.id;
}

export function drawManage(journal) {
  const view = el("div", "notice-page manage-page");
  view.append(button("link back", "← Back", () => hooks.closeManage()));
  view.append(el("h1", "", `Manage ${shownName({ ...journal, archived: info?.archived })}`));
  if (info) view.append(el("p", "quiet hint", `Volume ${info.volume}`));
  if (isAdmin()) view.append(...topicsSection());
  if (isMod()) view.append(...peopleSection());
  if (isAdmin()) view.append(...adminsSection());
  if (isAdmin() && info) view.append(...settingsSection(info));
  if (isAdmin()) view.append(...volumeSection(journal, approvalsNeeded()));
  // Typing in "find a member" redraws; keep the cursor where it was.
  keepFocus(() => page.replaceChildren(view));
}

// After a change, load the journal again and redraw this page.
function changed(work) {
  act(Promise.resolve(work).then(() => hooks.refresh()));
}

function topicsSection() {
  const lines = [el("h2", "", "Topics")];
  const topics = state.topics;
  topics.forEach((topic, at) => {
    lines.push(editing.has(topic.id) ? topicForm(topic) : topicRow(topic, at, topics.length));
  });
  lines.push(newTopicForm());
  return lines;
}

function topicRow(topic, at, count) {
  const row = el("div", "manage-row");
  const words = el("div", "manage-words");
  words.append(el("div", topic.archived ? "manage-title muted" : "manage-title", topic.title));
  const notes = [];
  if (topic.post_rights === "mods") notes.push("only mods start posts");
  if (topic.archived) notes.push("archived: no new posts");
  if (topic.description) notes.unshift(topic.description);
  if (notes.length) words.append(el("div", "meta", notes.join(" · ")));
  const buttons = el("div", "form-buttons");
  const up = button("link", "↑", () => changed(api.moveTopic(topic.id, true)));
  up.disabled = at === 0;
  up.title = "Move up";
  const down = button("link", "↓", () => changed(api.moveTopic(topic.id, false)));
  down.disabled = at === count - 1;
  down.title = "Move down";
  const edit = () => {
    editing.set(topic.id, { title: topic.title, description: topic.description });
    hooks.refreshManage();
  };
  const rights = topic.post_rights === "mods" ? "Let members start posts" : "Only mods start posts";
  const flipRights = () => api.updateTopic(topic.id, { modsOnly: topic.post_rights !== "mods" });
  const archive = topic.archived ? "Unarchive" : "Archive";
  buttons.append(
    up,
    down,
    button("link", "Edit", edit),
    button("link", rights, () => changed(flipRights())),
    button("link", archive, () => changed(api.updateTopic(topic.id, { archived: !topic.archived }))),
  );
  row.append(words, buttons);
  return row;
}

function topicForm(topic) {
  const typed = editing.get(topic.id);
  const form = el("div", "manage-form");
  const title = textInput("Title", typed.title, 100, (value) => {
    typed.title = value;
  });
  const description = textInput("Description (optional)", typed.description, 500, (value) => {
    typed.description = value;
  });
  const save = async () => {
    const change = {};
    if (typed.title !== topic.title) change.title = typed.title;
    if (typed.description !== topic.description) change.description = typed.description;
    if (Object.keys(change).length > 0) await api.updateTopic(topic.id, change);
    editing.delete(topic.id);
    await hooks.refresh();
  };
  const cancel = () => {
    editing.delete(topic.id);
    hooks.refreshManage();
  };
  const buttons = el("div", "form-buttons");
  buttons.append(button("send", "Save", () => act(save())), button("link", "Cancel", cancel));
  form.append(title, description, buttons);
  return form;
}

function newTopicForm() {
  const form = el("div", "manage-form");
  form.append(el("h2", "", "New topic"));
  const title = textInput("Title", fresh.title, 100, (value) => {
    fresh.title = value;
  });
  const description = textInput("Description (optional)", fresh.description, 500, (value) => {
    fresh.description = value;
  });
  const label = el("label", "show-secret");
  const modsOnly = el("input");
  modsOnly.type = "checkbox";
  modsOnly.checked = fresh.modsOnly;
  modsOnly.addEventListener("change", () => {
    fresh.modsOnly = modsOnly.checked;
  });
  label.append(modsOnly, "Only mods start posts");
  const make = async () => {
    await api.createTopic(fresh.title, fresh.description, fresh.modsOnly);
    fresh.title = "";
    fresh.description = "";
    fresh.modsOnly = false;
    await hooks.refresh();
  };
  const buttons = el("div", "form-buttons");
  buttons.append(button("send", "Make topic", () => act(make())));
  form.append(title, description, label, buttons);
  return form;
}

function peopleSection() {
  const redraw = () => hooks.refreshManage();
  const admins = members.filter((m) => m.role === "admin").length;
  const lines = [el("h2", "", "People")];
  const staff = members.filter((m) => m.role !== null);
  for (const member of staff) lines.push(personRow(member, admins, redraw));
  const find = textInput("Find a member by name", finding, 64, (value) => {
    finding = value;
    hooks.refreshManage();
  });
  find.dataset.field = "manage:find";
  lines.push(find);
  const wanted = finding.trim().toLowerCase();
  const plain = members
    .filter((m) => m.role === null)
    .filter((m) => !wanted || nameFor(m.id, m.name).toLowerCase().includes(wanted) || m.name.includes(wanted));
  for (const member of plain.slice(0, SHOWN_MEMBERS)) lines.push(personRow(member, admins, redraw));
  if (plain.length > SHOWN_MEMBERS) {
    lines.push(el("p", "quiet hint", `${plain.length - SHOWN_MEMBERS} more. Type a name to find them.`));
  }
  return lines;
}

function personRow(member, admins, redraw) {
  const row = el("div", "manage-row");
  const words = el("div", "manage-words");
  words.append(person(member.id, member.name, member.sigil));
  if (member.role) words.append(el("span", "meta", ` · ${member.role}`));
  const who = { id: member.id, name: nameFor(member.id, member.name), role: member.role, member: true };
  row.append(words, personTools(who, admins, redraw));
  return row;
}

function textInput(placeholder, value, max, onInput) {
  const box = el("input", "title-box");
  box.type = "text";
  box.placeholder = placeholder;
  box.maxLength = max;
  box.value = value;
  box.addEventListener("input", () => onInput(box.value));
  return box;
}
