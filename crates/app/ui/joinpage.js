// Join a journal (SPEC §6.6): paste the link someone sent you, and type
// your passphrase. You get a fresh identity there, so your journals can't
// be linked. Over the network by default; from a folder (as on a USB
// stick) if you have one.

import * as api from "./api.js";
import { button, el } from "./dom.js";
import { act, hooks } from "./hooks.js";
import { secretBox, showToggle } from "./secret.js";
import { forgotLink } from "./setuppage.js";
import { state } from "./state.js";

let page = null;
// What's typed so far, kept so a redraw never loses it.
let typed = null;
let after = null;

export function setUp(pageNode) {
  page = pageNode;
}

// Open the join page. `opened(id)` opens the journal once in; `cancel()`
// goes back.
export function startJoin(opened, cancel) {
  state.setupOpen = true;
  typed = { link: "", via: "", folder: "", useFolder: false, more: false };
  after = { opened, cancel };
  draw();
}

function field(key, placeholder, multi) {
  const box = el(multi ? "textarea" : "input", multi ? "text-box" : "title-box");
  if (multi) box.rows = 3;
  box.placeholder = placeholder;
  box.value = typed[key];
  box.addEventListener("input", () => {
    typed[key] = box.value;
  });
  return box;
}

function draw() {
  const view = el("div", "setup-page");
  view.append(el("h1", "", "Join a journal"));
  view.append(el("p", "", "Paste the link someone sent you."));
  view.append(field("link", "jrnl:…", true));
  view.append(...extras());
  const secret = secretBox("Your passphrase");
  const go = () => act(join(secret.value));
  secret.addEventListener("keydown", (event) => {
    if (event.key === "Enter") go();
  });
  view.append(el("p", "quiet hint", "The passphrase you picked when you set up the app. You get a new identity in this journal, made from your seed."));
  view.append(secret, showToggle([secret]));
  const row = el("div", "form-buttons");
  row.append(button("send", "Join", go), button("link", "Cancel", cancel));
  view.append(row, forgotLink(() => {
    state.setupOpen = true;
    draw();
  }));
  page.replaceChildren(view);
  view.querySelector("textarea")?.focus();
}

// Ways in besides the internet, out of sight until asked for.
function extras() {
  if (!typed.more) {
    const show = () => {
      typed.more = true;
      draw();
    };
    return [button("link quiet", "Other ways to join…", show)];
  }
  const parts = [
    el("h2", "", "On a local network"),
    el("p", "quiet hint", "If you and the inviter are on the same network with no internet, type the address their app shows, like NODE_ID@192.168.1.5:4000."),
    field("via", "Address (you can leave this blank)", false),
    el("h2", "", "From a folder"),
    el("p", "quiet hint", "If someone gave you their journal on a USB stick or in a shared folder, type the folder's path."),
  ];
  const pick = el("input");
  pick.type = "checkbox";
  pick.checked = typed.useFolder;
  pick.addEventListener("change", () => {
    typed.useFolder = pick.checked;
    draw();
  });
  const row = el("label", "choice");
  row.append(pick, el("span", "", "Join from a folder instead of the network"));
  parts.push(row);
  if (typed.useFolder) parts.push(field("folder", "/media/usb/journal", false));
  return parts;
}

async function join(passphrase) {
  if (!typed.link.trim()) return hooks.report("Paste the link first.");
  if (typed.useFolder && !typed.folder.trim()) return hooks.report("Type the folder's path.");
  const joined = await api.joinJournal(
    typed.link,
    passphrase,
    typed.via,
    typed.useFolder ? typed.folder : null,
  );
  finish();
  if (!joined.member) {
    hooks.report("You're in. Your invite will count once the journal syncs again.");
  }
  await after.opened(joined.journal.id);
}

function cancel() {
  finish();
  after.cancel();
}

function finish() {
  typed = null;
  state.setupOpen = false;
}
