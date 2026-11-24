// Someone's page: their sigil and names, their fingerprint, your petname
// for them, and their posts in this journal (SPEC §4.7, §5.4).

import * as api from "./api.js";
import { button, el } from "./dom.js";
import { act, hooks } from "./hooks.js";
import { noteLine } from "./notes.js";
import { copyWords, wordList } from "./setuppage.js";
import { nameFor, ownName, sigil } from "./sigil.js";
import { state } from "./state.js";
import { ago } from "./time.js";

let page = null;
// What the page shows: { info, posts, more, fullPrint, offer, typed }.
let shown = null;

export function setUp(pageNode) {
  page = pageNode;
}

export async function loadPerson(id) {
  const info = await api.person(id);
  const list = await api.postsBy(id, 0);
  const same = shown && shown.info.id === id;
  shown = {
    info,
    posts: list.posts,
    more: list.more,
    fullPrint: same && shown.fullPrint,
    offer: same ? shown.offer : null,
    typed: same ? shown.typed : (state.petnames[id] ?? ""),
    // Your words, only while you have them showing.
    words: same ? shown.words : null,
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
  // Petnames are for other people; your own page has your words instead.
  if (you) view.append(backupSection());
  else view.append(petnameForm(info));
  view.append(postList(info));
  page.replaceChildren(view);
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

// On your own page: see your 24 words again, with your passphrase.
function backupSection() {
  const box = el("div", "backup");
  box.append(el("h2", "", "Your 24 words"));
  if (shown.words) {
    box.append(wordList(shown.words));
    const hide = () => {
      shown.words = null;
      drawPerson();
    };
    const row = el("div", "form-buttons");
    row.append(
      button("link", "Copy", () => act(copyWords(shown.words))),
      button("link", "Hide", hide),
    );
    box.append(row);
    return box;
  }
  box.append(el("p", "quiet hint", "They bring back everything on a new computer. Type your passphrase to see them."));
  const row = el("div", "form-buttons");
  const secret = el("input", "title-box");
  secret.type = "password";
  secret.placeholder = "Passphrase";
  const reveal = async () => {
    shown.words = await api.seedWords(secret.value);
    drawPerson();
  };
  secret.addEventListener("keydown", (event) => {
    if (event.key === "Enter") act(reveal());
  });
  row.append(secret, button("link", "Show my 24 words", () => act(reveal())));
  box.append(row);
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
