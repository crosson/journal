// The open journal's info page: what it is, who runs it, how busy it is,
// how sync is going, and a way to invite someone. Times are what people's
// clocks said, so they are shown as claims (SPEC §11).

import * as api from "./api.js";
import { button, el } from "./dom.js";
import { act, hooks } from "./hooks.js";
import { shownName } from "./picker.js";
import { copyText } from "./setuppage.js";
import { person } from "./sigil.js";
import { canWrite, isMod } from "./state.js";
import { words as syncWords } from "./statusbar.js";
import { ago } from "./time.js";

let page = null;
// { info, sync, names, invite } as last loaded.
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
  const names = new Map((await api.journals()).map((j) => [j.id, shownName(j)]));
  const invite = shown?.journal?.id === journal.id ? shown.invite : null;
  shown = { journal, info, sync, names, invite };
}

export function drawInfo() {
  if (!shown) return;
  const { journal, info } = shown;
  const view = el("div", "notice-page info-page");
  view.append(button("link back", "← Back", () => hooks.closeInfo()));
  view.append(el("h1", "", shownName({ ...journal, archived: info.archived })));
  if (isMod()) view.append(button("link", "Manage this journal", () => hooks.openManage()));
  if (info.description) view.append(el("p", "bio", info.description));
  view.append(
    ...aboutSection(info),
    ...peopleSection(info),
    ...activitySection(info),
    ...syncSection(info),
    ...sizeSection(info),
    ...lineageSection(info),
    ...inviteSection(),
  );
  page.replaceChildren(view);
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
    line(how),
  );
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
