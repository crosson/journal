// For mods: posts and comments waiting for approval, and who is on
// probation (SPEC §6.4). Admins also see proposals waiting for their yes
// (SPEC §6.9). The button in the bar shows how many wait.

import * as api from "./api.js";
import { button, el } from "./dom.js";
import { act, hooks, write } from "./hooks.js";
import { isAdmin, isMod, isMuted } from "./state.js";
import { person } from "./sigil.js";
import { ago } from "./time.js";

let page = null;
// { items, more, probation } as last loaded.
let shown = null;
// Admin proposals still waiting for your yes (SPEC §6.9).
let votes = [];

export function setUp(pageNode) {
  page = pageNode;
}

export function waitingButton() {
  const node = button("link waiting", "", () => hooks.openWaiting());
  node.hidden = true;
  return node;
}

// Load the list, and show its count on the button. Only mods see it.
export async function loadWaiting(node) {
  if (!isMod()) {
    shown = null;
    node.hidden = true;
    return;
  }
  shown = await api.waiting();
  votes = isAdmin() ? (await api.admins()).votes.filter((v) => !v.you_agreed) : [];
  const count = shown.items.length + votes.length;
  node.textContent = `${shown.more ? `${count}+` : count} waiting`;
  node.hidden = count === 0;
}

export function drawWaiting() {
  const view = el("div", "notice-page");
  view.append(button("link back", "← Back", () => hooks.closeWaiting()));
  view.append(el("h1", "", "Waiting for approval"));
  if (votes.length > 0) {
    view.append(el("h1", "", "Admins to agree"));
    for (const vote of votes) view.append(voteRow(vote));
  }
  const items = shown?.items ?? [];
  if (items.length === 0 && votes.length === 0) view.append(el("p", "quiet", "Nothing is waiting."));
  for (const item of items) view.append(heldRow(item));
  if (shown?.more) view.append(el("p", "quiet", "More are waiting. Approve these to see them."));
  const probation = shown?.probation ?? [];
  if (probation.length > 0) {
    view.append(el("h1", "", "On probation"));
    view.append(el("p", "quiet hint", "Their posts wait for a mod until enough are approved. Let someone off if you know them."));
    for (const member of probation) view.append(probationRow(member));
  }
  page.replaceChildren(view);
}

function heldRow(item) {
  const row = el("div", "held");
  const meta = el("div", "meta");
  const where = item.is_comment ? `comment on “${item.title}”` : "post";
  meta.append(person(item.author, item.name, item.sigil), ` · ${ago(item.time)} · ${where}`);
  // A mod still sees people they muted here, so no one is stuck waiting.
  if (isMuted(item.author)) meta.append(" · (muted)");
  row.append(meta);
  if (!item.is_comment) row.append(el("div", "held-title", item.title));
  row.append(el("p", "held-words", item.words));
  const open = () => hooks.showPost({ id: item.post, topic: item.topic }, item.is_comment ? item.id : undefined);
  const buttons = el("div", "form-buttons");
  buttons.append(
    button("send", "Approve", () => write(api.approve(item.id))),
    button("link", "Open", () => act(open())),
  );
  row.append(buttons);
  return row;
}

function voteRow(vote) {
  const row = el("div", "held");
  const meta = el("div", "meta");
  meta.append(person(vote.proposer, vote.proposer_name, vote.proposer_sigil), ` proposes · ${ago(vote.time)}`);
  const name = vote.name;
  const words = {
    add_admin: `Make ${name} an admin`,
    remove_admin: `Remove ${name} as admin`,
    archive: "Archive this journal",
  }[vote.kind] ?? vote.kind;
  const buttons = el("div", "form-buttons");
  buttons.append(button("link", "Open on the Manage page", () => hooks.openManage()));
  row.append(meta, el("div", "held-title", `${words} · ${vote.agreed} of ${vote.majority} agree`), buttons);
  return row;
}

function probationRow(member) {
  const row = el("div", "held");
  const meta = el("div", "meta");
  meta.append(person(member.id, member.name, member.sigil), ` · ${probationText(member)}`);
  row.append(meta, letOffButton(member.id));
  return row;
}

export function probationText(member) {
  return `${member.counted_posts} of ${member.bar} approved posts`;
}

export function letOffButton(id) {
  return button("link", "Let off probation", () => write(api.approve(id)));
}
