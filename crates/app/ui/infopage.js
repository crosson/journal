// The open journal's info page: what it is, who runs it, how busy it is,
// how sync is going, and a way to invite someone. Times are what people's
// clocks said, so they are shown as claims (SPEC §11).

import * as api from "./api.js";
import { button, el } from "./dom.js";
import { act, hooks } from "./hooks.js";
import { shownName } from "./picker.js";
import { blockButton, nodeText } from "./nodes.js";
import { copyText } from "./setuppage.js";
import { person } from "./sigil.js";
import { canWrite, isMod, state } from "./state.js";
import { words as syncWords } from "./statusbar.js";
import { ago } from "./time.js";
import { cancelAllImageLoads, cancelAutomaticImageLoads } from "./post.js";

let page = null;
// { journal, info, sync, names, others, kept, invite, deleting } as last
// loaded. `deleting` is null, or { sure } while you are asked to confirm.
let shown = null;

const JOINING = {
  open: "Anyone can join.",
  invite: "People join with an invite.",
  approval: "People ask to join, and a mod lets them in.",
};

export function setUp(pageNode) {
  page = pageNode;
}

export async function loadInfo(journal) {
  const info = await api.journalInfo();
  const sync = await api.syncState().catch(() => null);
  const listed = await api.journals();
  const names = new Map(listed.map((j) => [j.id, shownName(j)]));
  const others = listed.filter((j) => j.id !== journal.id).map((j) => j.id);
  const kept = await api.keyKeptFor(journal.id);
  const same = shown?.journal?.id === journal.id;
  const invite = same ? shown.invite : null;
  const deleting = same ? shown.deleting : null;
  shown = { journal, info, sync, names, others, kept, invite, deleting };
}

export function drawInfo() {
  if (!shown) return;
  const { journal, info } = shown;
  const view = el("div", "notice-page info-page");
  view.append(button("link back", "← Back", () => hooks.closeInfo()));
  view.append(el("h1", "", shownName({ ...journal, archived: info.archived })));
  if (isMod()) view.append(button("link", "Manage this journal", () => hooks.openManage()));
  if (info.description) view.append(el("p", "bio", info.description));
  if (info.protocol >= 2 && info.images === "click") view.append(imagePreference(journal));
  view.append(
    ...aboutSection(info),
    ...peopleSection(info),
    ...activitySection(info),
    ...syncSection(info),
    ...sizeSection(info),
    ...lineageSection(info),
    ...inviteSection(),
    ...keepingSection(journal),
  );
  page.replaceChildren(view);
}

function imagePreference(journal) {
  const settings = el("div", "image-preferences");
  settings.append(imageCheck(
    journal,
    !state.imagesOff,
    "jrnl-images-off",
    " Allow checked images in this journal on this device",
    (checked) => { state.imagesOff = !checked; },
  ));
  settings.append(imageCheck(
    journal,
    state.imagesAuto,
    "jrnl-images-auto",
    " Automatically display checked images when posts are opened",
    (checked) => { state.imagesAuto = checked; },
  ));
  return settings;
}

function imageCheck(journal, checked, key, text, update) {
  const label = el("label", "image-preference");
  const input = el("input");
  input.type = "checkbox";
  input.checked = checked;
  input.addEventListener("change", () => {
    update(input.checked);
    const value = key === "jrnl-images-off" ? !input.checked : input.checked;
    localStorage.setItem(`${key}:${journal.id}`, String(value));
    if (key === "jrnl-images-off" && !input.checked) cancelAllImageLoads();
    if (key === "jrnl-images-auto" && !input.checked) cancelAutomaticImageLoads();
    hooks.refresh();
  });
  label.append(input, text);
  return label;
}

function section(title, ...lines) {
  return [el("h2", "", title), ...lines];
}

function line(...parts) {
  const node = el("p", "info-line");
  node.append(...parts);
  return node;
}

function aboutSection(info) {
  const started = line("Started ", dateText(info.started), " by ");
  started.append(person(info.founder, info.founder_name, info.founder_sigil));
  const probation = info.probation_posts === 0
    ? "New members post freely from the start."
    : `New members need ${info.probation_posts} approved posts before their posts show right away.`;
  return section(
    "About",
    line(`Volume ${info.volume}`),
    started,
    line(info.private ? "Private: only members can read it." : "Public: anyone with a link can read it."),
    line(JOINING[info.admission] ?? info.admission),
    line(probation),
    line(`Posts and comments may be up to ${kb(info.post_max_bytes)}.`),
  );
}

function peopleSection(info) {
  const lines = [line(count(info.members, "member", "members"))];
  for (const member of info.staff) {
    lines.push(line(person(member.id, member.name, member.sigil), ` · ${member.role}`));
  }
  return section("People", ...lines);
}

function activitySection(info) {
  const last = info.last_activity ? `last activity ${ago(info.last_activity)}` : "nothing yet";
  return section(
    "Activity",
    line(`${count(info.posts, "post", "posts")} · ${count(info.comments, "comment", "comments")} · ${last}`),
    line(`${count(info.posts_this_week, "post", "posts")} this week · ${info.posts_this_month} this month`),
  );
}

function syncSection(info) {
  const status = shown.sync ? syncWords(shown.sync) : "Sync is off";
  const missed = info.peers_missed > 0 ? ` · ${info.peers_missed} not answering` : "";
  const how = info.uses_gossip
    ? "News comes right away from whoever is online."
    : "Private, so it checks with other members every two minutes and tells no one else it is active.";
  return section(
    "Sync",
    line(status),
    line(`${count(info.peers_known, "peer", "peers")} known${missed}`),
    ...info.peers.map(peerRow),
    line(how),
  );
}

// One peer, and a way to block it in every journal (SPEC §15.4).
function peerRow(peer) {
  const row = el("div", "device");
  row.append(nodeText(peer.node));
  const notes = [];
  if (peer.blocked_by_hand) notes.push("blocked by you");
  else if (peer.ignored_because) notes.push(`ignored for now: ${peer.ignored_because}`);
  else if (peer.blocked_us) notes.push("it blocked us for now, maybe for too many sessions at once");
  else if (peer.missed) notes.push("not answering");
  if (notes.length) row.append(el("span", "meta", notes.join(" · ")));
  const redraw = () => act(loadInfo(shown.journal).then(drawInfo));
  row.append(blockButton(peer.node, peer.blocked_by_hand, redraw));
  return row;
}

function sizeSection(info) {
  const lines = [
    line(`${count(info.entries, "entry", "entries")} · ${mb(info.disk_bytes)} on this computer`),
  ];
  // Admins should think about archive-and-continue past this (SPEC §7.2).
  if (info.disk_bytes >= info.archive_warn_bytes) {
    lines.push(el("p", "warning-text", `It is past ${mb(info.archive_warn_bytes)}. Admins may want to start a new volume and archive this one.`));
  }
  return section("Size", ...lines);
}

function lineageSection(info) {
  const lines = [];
  if (info.forked_from) lines.push(line("Forked from ", journalName(info.forked_from), "."));
  if (info.follows) lines.push(line("Continues ", journalName(info.follows), "."));
  if (info.archived) {
    lines.push(info.continues_in
      ? line("Archived. It continues in ", journalName(info.continues_in), ".")
      : line("Archived: read-only for good."));
  }
  return lines.length ? section("History", ...lines) : [];
}

function inviteSection() {
  if (!canWrite()) return [];
  const lines = [el("p", "quiet hint", "The link names this computer, so people join through you. Others can sync with them after that.")];
  const row = el("div", "form-buttons");
  const uses = el("select");
  for (const n of [1, 5, 25]) {
    const option = el("option", "", n === 1 ? "For 1 person" : `For ${n} people`);
    option.value = String(n);
    uses.append(option);
  }
  const make = async () => {
    shown.invite = await api.makeInvite(Number(uses.value));
    drawInfo();
  };
  row.append(uses, button("send", "Make an invite", () => act(make())));
  lines.push(row);
  if (shown.invite) {
    lines.push(el("code", "invite-link", shown.invite));
    const copy = el("div", "form-buttons");
    copy.append(button("link", "Copy", () => act(copyText(shown.invite, "Copied. Send it to the people you invite."))));
    lines.push(copy);
  }
  return section("Invite someone", ...lines);
}

// Put away or delete, on this computer only (SPEC §12.2). Not while it is
// open, so another journal opens first.
function keepingSection(journal) {
  const lines = [el("p", "quiet hint", "These change only this computer. Nobody is told, and you stay a member.")];
  if (shown.others.length === 0) {
    lines.push(el("p", "quiet hint", "To put this journal away or delete it, start or join another one first."));
    return section("On this computer", ...lines);
  }
  lines.push(el("p", "quiet hint", "Put away: it leaves your list and stops syncing, but stays here. Bring it back from the journal list."));
  const row = el("div", "form-buttons");
  row.append(
    button("link", "Put away", () => act(putAway(journal))),
    button("link danger", "Delete from this computer…", () => {
      shown.deleting = { sure: false };
      drawInfo();
    }),
  );
  lines.push(row);
  if (shown.deleting) lines.push(deleteBox(journal));
  return section("On this computer", ...lines);
}

function deleteBox(journal) {
  const box = el("div", "manage-form");
  box.append(el("p", "warning-text", "This deletes the journal from this computer: its posts, your settings, all of it. It can't be undone here. To come back, you need a new invite, and you join as someone new."));
  const key = shown.kept.length > 0
    ? `Your key for it stays, because ${shown.kept.join(", ")} uses the same identity.`
    : "Your key for your identity in it is deleted too.";
  box.append(el("p", "quiet hint", key));
  const sure = el("label", "show-secret");
  const check = el("input");
  check.type = "checkbox";
  check.checked = shown.deleting.sure;
  check.addEventListener("change", () => {
    shown.deleting.sure = check.checked;
    drawInfo();
  });
  sure.append(check, "I understand");
  const buttons = el("div", "form-buttons");
  const remove = button("send", "Delete from this computer", () => act(deleteHere(journal)));
  remove.disabled = !shown.deleting.sure;
  buttons.append(remove, button("link", "Cancel", () => {
    shown.deleting = null;
    drawInfo();
  }));
  box.append(sure, buttons);
  return box;
}

async function putAway(journal) {
  const away = shown.others[0];
  await hooks.openJournal(away);
  await api.putAwayJournal(journal.id);
  hooks.report(`Put away “${journal.name}”. Bring it back from the journal list.`);
}

async function deleteHere(journal) {
  const away = shown.others[0];
  await hooks.openJournal(away);
  await api.deleteJournal(journal.id);
  hooks.report(`Deleted “${journal.name}” from this computer.`);
}

// A journal's name if you have it here, else the start of its ID.
function journalName(id) {
  return shown.names.get(id) ?? `${id.slice(0, 12)}…`;
}

function count(n, one, many) {
  return `${n.toLocaleString()} ${n === 1 ? one : many}`;
}

function dateText(time) {
  return new Date(time).toLocaleDateString();
}

function kb(bytes) {
  return `${Math.round(bytes / 1024)} KB`;
}

function mb(bytes) {
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}
