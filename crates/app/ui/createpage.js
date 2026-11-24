// Start a journal (SPEC §6.8): one page with every choice, then the new
// journal's sigil and first invite link. The defaults are the ones the
// spec recommends, so most people only type a name.

import * as api from "./api.js";
import { button, el } from "./dom.js";
import { act, hooks } from "./hooks.js";
import { secretBox, showToggle } from "./secret.js";
import { copyText, forgotLink } from "./setuppage.js";
import { sigil } from "./sigil.js";
import { state } from "./state.js";

let page = null;
// The answers so far, kept so a redraw never loses them.
let plan = null;
// What to do when finished or cancelled.
let after = null;

export function setUp(pageNode) {
  page = pageNode;
}

// Open the wizard. `opened(id)` runs to open the new journal; `cancel()`
// to go back.
export function startCreate(opened, cancel) {
  state.setupOpen = true;
  plan = {
    name: "",
    description: "",
    template: "classic",
    private: false,
    admission: "invite",
    probation: "standard",
    oneAdmin: false,
  };
  after = { opened, cancel };
  drawForm();
}

function drawForm() {
  const view = el("div", "setup-page create-page");
  view.append(el("h1", "", "Start a journal"));
  view.append(...nameSection(), ...templateSection(), ...visibilitySection());
  view.append(...admissionSection(), ...probationSection(), ...adminSection());
  view.append(...passphraseSection());
  page.replaceChildren(view);
  view.querySelector("input")?.focus();
}

function section(title, hint) {
  const parts = [el("h2", "", title)];
  if (hint) parts.push(el("p", "quiet hint", hint));
  return parts;
}

function textField(key, placeholder, max, multi) {
  const box = el(multi ? "textarea" : "input", multi ? "text-box" : "title-box");
  if (multi) box.rows = 2;
  box.maxLength = max;
  box.placeholder = placeholder;
  box.value = plan[key];
  box.addEventListener("input", () => {
    plan[key] = box.value;
  });
  return box;
}

// A set of choices; picking one may redraw, as when it changes others.
function choices(key, options, redraw) {
  const group = el("div", "choices");
  for (const [value, label, hint, disabled] of options) {
    const row = el("label", disabled ? "choice off" : "choice");
    const pick = el("input");
    pick.type = "radio";
    pick.name = key;
    pick.checked = plan[key] === value;
    pick.disabled = Boolean(disabled);
    pick.addEventListener("change", () => {
      plan[key] = value;
      if (redraw) drawForm();
    });
    const words = el("span", "choice-words");
    words.append(el("span", "", label));
    if (hint) words.append(el("span", "quiet hint", hint));
    row.append(pick, words);
    group.append(row);
  }
  return group;
}

function nameSection() {
  return [
    ...section("Name", "Names aren't unique: anyone can use the same one. The sigil and ID are what set your journal apart."),
    textField("name", "Journal name", 64, false),
    textField("description", "What it's about (you can leave this blank)", 500, true),
  ];
}

function templateSection() {
  return [
    ...section("Start with"),
    choices("template", [
      ["classic", "Classic forum", "An Admin topic only mods post in, with pinned Rules to edit, and a General topic."],
      ["blank", "Blank", "No topics. You add your own."],
    ]),
  ];
}

function visibilitySection() {
  const toPrivate = () => {
    if (plan.private && plan.admission === "open") plan.admission = "invite";
  };
  const group = choices("private", [
    [false, "Public", "Anyone with a link can read it."],
    [true, "Private", "Only members can read it."],
  ]);
  group.addEventListener("change", () => {
    toPrivate();
    drawForm();
  });
  return [...section("Who can read it"), group];
}

function admissionSection() {
  return [
    ...section("How people get in"),
    choices("admission", [
      ["invite", "Invite only (recommended)", "Members send invite links."],
      ["approval", "Ask to join", "Anyone can ask; a mod says yes."],
      [
        "open",
        "Anyone",
        plan.private ? "Not for private journals." : "Anyone with the link walks in. Expect spam.",
        plan.private,
      ],
    ]),
  ];
}

function probationSection() {
  return [
    ...section("New members", "Their first posts wait for a mod's OK, then they post freely."),
    choices("probation", [
      ["light", "Light", "1 approved post"],
      ["standard", "Standard", "3 approved posts"],
      ["strict", "Strict", "10 approved posts"],
    ]),
  ];
}

function adminSection() {
  const ok = el("input");
  ok.type = "checkbox";
  ok.checked = plan.oneAdmin;
  ok.addEventListener("change", () => {
    plan.oneAdmin = ok.checked;
  });
  const row = el("label", "choice");
  row.append(ok, el("span", "", "I understand, and will add admins as people join."));
  return [
    ...section("Admins", "You start as the only admin. Single-admin journals can be taken over by anyone who steals that one key. We strongly recommend 3 admins."),
    row,
  ];
}

function passphraseSection() {
  const secret = secretBox("Your passphrase");
  const go = () => act(create(secret.value));
  secret.addEventListener("keydown", (event) => {
    if (event.key === "Enter") go();
  });
  const row = el("div", "form-buttons");
  row.append(button("send", "Start journal", go), button("link", "Cancel", cancel));
  const backToForm = () => {
    state.setupOpen = true;
    drawForm();
  };
  return [
    ...section(
      "Your passphrase",
      "The one you picked when you set up the app. Your new journal gets its own identity, made from your seed.",
    ),
    secret,
    showToggle([secret]),
    row,
    forgotLink(backToForm),
  ];
}

async function create(passphrase) {
  if (!plan.name.trim()) return hooks.report("Give your journal a name.");
  if (!plan.oneAdmin) return hooks.report("Tick the box about admins first.");
  const founded = await api.createJournal(
    {
      name: plan.name,
      description: plan.description,
      template: plan.template,
      private: plan.private,
      admission: plan.admission,
      probation: plan.probation,
    },
    passphrase,
  );
  drawDone(founded);
}

function drawDone(founded) {
  const view = el("div", "setup-page");
  const head = el("div", "person-head");
  head.append(sigil(founded.journal.sigil, "big"), el("h1", "", founded.journal.name));
  view.append(head);
  if (founded.invite) {
    view.append(el("p", "", "Your journal is ready. Send this link to people you want in; it lets in up to 10."));
    view.append(el("p", "seed-words", founded.invite));
    const copied = "Copied. Send it to the people you want in.";
    const copy = button("link", "Copy link", () => act(copyText(founded.invite, copied)));
    view.append(copy);
  } else {
    view.append(el("p", "", "Your journal is ready. Sync isn't running, so make an invite once it is."));
  }
  const open = () => {
    finish();
    act(after.opened(founded.journal.id));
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
