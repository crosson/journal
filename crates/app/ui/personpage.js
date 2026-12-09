// Someone's page: their sigil and names, their fingerprint, your petname
// for them, and their posts in this journal (SPEC §4.7, §5.4).

import * as api from "./api.js";
import { button, el } from "./dom.js";
import { act, hooks, write } from "./hooks.js";
import { secretBox, showToggle } from "./secret.js";
import { noteLine } from "./notes.js";
import { backupBox } from "./setuppage.js";
import { nameFor, ownName, sigil } from "./sigil.js";
import { isMod, isMuted, loadProfiles, state } from "./state.js";
import { ago } from "./time.js";
import { letOffButton, probationText } from "./waitingpage.js";
import { advancedDrawer, loadAdvanced } from "./advanced.js";
import { devicesBox, mutedBox, passphraseForm } from "./yourpage.js";
import { personTools } from "./peopletools.js";
import { themeSection } from "./theme.js";

let page = null;
// What the page shows: { info, posts, more, fullPrint, offer, typed }.
let shown = null;

export function setUp(pageNode) {
  page = pageNode;
}

export async function loadPerson(id) {
  const info = await api.person(id);
  const list = await api.postsBy(id, 0);
  const yours = Boolean(state.you) && state.you.id === id;
  const devices = yours ? await api.devices() : [];
  const mutes = yours ? await api.mutes() : null;
  const same = shown && shown.info.id === id;
  const advancedOpen = yours && same && shown.advancedOpen;
  const advanced = advancedOpen ? await loadAdvanced() : null;
  // Stepping down warns the last admin, so count them.
  const admins = yours && info.role === "admin"
    ? (await api.members()).filter((m) => m.role === "admin").length
    : 0;
  shown = {
    info,
    devices,
    mutes,
    advancedOpen,
    advanced,
    admins,
    posts: list.posts,
    more: list.more,
    fullPrint: same && shown.fullPrint,
    offer: same ? shown.offer : null,
    typed: same ? shown.typed : (state.petnames[id] ?? ""),
    // Your name and bio as you type them, on your own page.
    mine: same ? shown.mine : null,
  };
}

export function drawPerson() {
  if (!shown) return;
  const { info } = shown;
  const you = state.you && state.you.id === info.id;
  const view = el("div", "person-page");
  view.append(button("link back", "← Back", () => hooks.closePerson()));
  const head = el("div", "person-head");
  const names = el("div", "person-names");
  names.append(el("h1", "", nameFor(info.id, info.name)));
  const own = ownName(info.id);
  const calls = own ? ` · calls themself “${own}”` : "";
  names.append(el("div", "quiet", `${info.name}${calls}${roleText(info, you)}`));
  head.append(sigil(info.sigil, "big"), names);
  view.append(head);
  const bio = state.profiles[info.id]?.bio;
  if (bio) view.append(el("p", "bio", bio));
  view.append(fingerprint(info));
  if (info.probation) view.append(probationLine(info));
  if (isMod() || (you && info.role)) {
    const who = { id: info.id, name: nameFor(info.id, info.name), role: info.role, member: info.member };
    view.append(personTools(who, shown.admins, drawPerson));
  }
  // Petnames are for other people; your own page has your words instead.
  if (you) {
    view.append(
      themeSection(),
      nameForm(info),
      backupBox(drawPerson),
      passphraseForm(drawPerson),
      devicesBox(shown.devices, () => act(reloadPerson(info.id))),
      mutedBox(shown.mutes),
      advancedDrawer(shown.advancedOpen, shown.advanced, toggleAdvanced, () => act(reloadPerson(info.id))),
    );
  } else {
    view.append(petnameForm(info), muteLine(info));
  }
  view.append(postList(info));
  page.replaceChildren(view);
}

function toggleAdvanced() {
  shown.advancedOpen = !shown.advancedOpen;
  act(reloadPerson(shown.info.id));
}

// Mute is only on this computer; nobody is told (SPEC §9.5).
function muteLine(info) {
  const line = el("p", "quiet");
  if (isMuted(info.id)) {
    line.append("Muted · ", button("link", "Unmute", () => write(api.setMute(info.id, false))));
  } else {
    line.append(button("link", "Mute", () => write(api.setMute(info.id, true))));
    line.append(" Leaves out their posts and notices, only on this computer.");
  }
  return line;
}

// New members' posts wait for a mod until enough are approved (SPEC §6.4).
function probationLine(info) {
  const line = el("p", "quiet");
  line.append(`On probation: ${probationText(info)}. `);
  if (isMod()) line.append(letOffButton(info.id));
  return line;
}

async function reloadPerson(id) {
  await loadPerson(id);
  drawPerson();
}

function roleText(info, you) {
  const parts = [];
  if (you) parts.push("you");
  if (info.role) parts.push(info.role);
  else if (!info.member) parts.push("not a member here");
  return parts.length ? ` · ${parts.join(" · ")}` : "";
}

// The short fingerprint, and the full one when trust matters.
function fingerprint(info) {
  const box = el("div", "fingerprint");
  box.append(el("span", "quiet", "Fingerprint "));
  box.append(el("code", "", shown.fullPrint ? info.full_fingerprint : info.short_fingerprint));
  const flip = () => {
    shown.fullPrint = !shown.fullPrint;
    drawPerson();
  };
  box.append(button("link", shown.fullPrint ? "Show less" : "Show all", flip));
  return box;
}

function petnameForm(info) {
  const form = el("div", "petname-form");
  form.append(el("label", "quiet", "Your name for them"));
  const row = el("div", "form-buttons");
  const box = el("input", "title-box");
  box.type = "text";
  box.maxLength = 64;
  box.placeholder = ownName(info.id) ?? info.name;
  box.dataset.field = `petname:${info.id}`;
  box.value = shown.typed;
  box.addEventListener("input", () => {
    shown.typed = box.value;
  });
  row.append(box, button("send", "Save", () => act(save(info.id, shown.typed))));
  if (info.id in state.petnames) {
    row.append(button("link quiet", "Remove", () => act(remove(info.id))));
  }
  form.append(row);
  if (shown.offer) {
    const offer = el("p", "note");
    offer.append(`Someone else is already called that. `);
    const take = () => {
      shown.typed = shown.offer;
      act(save(info.id, shown.offer));
    };
    offer.append(button("link", `Use “${shown.offer}”`, take));
    form.append(offer);
  }
  form.append(el("p", "quiet hint", "Only you see this name. It shows instead of theirs, next to their sigil."));
  return form;
}

async function save(id, name) {
  const offer = await api.setPetname(id, name);
  shown.offer = offer;
  state.petnames = await api.petnames();
  drawPerson();
}

async function remove(id) {
  await api.removePetname(id);
  shown.typed = "";
  shown.offer = null;
  state.petnames = await api.petnames();
  drawPerson();
}

// On your own page: the name others see next to your sigil here, and a
// bio. Anyone can claim any name, so it shows in italics as your claim.
function nameForm(info) {
  if (!shown.mine) {
    shown.mine = {
      name: ownName(info.id) ?? "",
      bio: state.profiles[info.id]?.bio ?? "",
    };
  }
  const box = el("div", "petname-form");
  box.append(el("h2", "", "Your name here"));
  box.append(el("p", "quiet hint", "Others see it next to your sigil in this journal. Your other journals don't share it, so they can't be linked."));
  const name = el("input", "title-box");
  name.maxLength = 64;
  name.placeholder = "Name";
  name.value = shown.mine.name;
  name.addEventListener("input", () => {
    shown.mine.name = name.value;
  });
  const bio = el("textarea", "text-box");
  bio.rows = 2;
  bio.maxLength = 500;
  bio.placeholder = "A few words about you (you can leave this blank)";
  bio.value = shown.mine.bio;
  bio.addEventListener("input", () => {
    shown.mine.bio = bio.value;
  });
  const secret = secretBox("Your passphrase");
  const save = async () => {
    if (!shown.mine.name.trim()) return hooks.report("Type a name first.");
    await api.setMyName(shown.mine.name, shown.mine.bio, secret.value);
    await loadProfiles();
    shown.mine = null;
    hooks.report("Saved. Others see it once they sync.");
    drawPerson();
  };
  const row = el("div", "form-buttons");
  row.append(secret, showToggle([secret]), button("send", "Save", () => act(save())));
  box.append(name, bio, row);
  return box;
}

function postList(info) {
  const box = el("div", "person-posts");
  box.append(el("h2", "", "Posts here"));
  if (shown.posts.length === 0) box.append(el("p", "quiet", "No posts here yet."));
  for (const post of shown.posts) {
    const row = button("person-post", "", () => act(hooks.showPost(post)));
    const title = post.note ? noteLine(post.note, "title muted") : el("span", "title", post.title);
    const topic = state.topics.find((t) => t.id === post.topic);
    const meta = [topic ? topic.title : "", ago(post.time)];
    if (post.comments > 0) meta.push(`${post.comments} comments`);
    row.append(title, el("span", "meta", meta.filter(Boolean).join(" · ")));
    box.append(row);
  }
  if (shown.more) {
    const more = async () => {
      const next = await api.postsBy(info.id, shown.posts.length);
      shown.posts.push(...next.posts);
      shown.more = next.more;
      drawPerson();
    };
    box.append(button("more", "Show more posts", () => act(more())));
  }
  return box;
}
