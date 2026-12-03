// First run: make a new identity, or import one made on a website, then
// seal the seed with a passphrase (SPEC §4.1, §4.4). Restoring the app's
// own 24 words is here too, and protecting the CLI's unprotected seed. The
// words leave the page's memory as soon as they are sealed.

import * as api from "./api.js";
import { button, el } from "./dom.js";
import { act, hooks } from "./hooks.js";
import { secretBox, showToggle } from "./secret.js";
import { sigil } from "./sigil.js";
import { state } from "./state.js";

let page = null;
// Where we are: { step, words, done } while setting up. Importing adds
// { link, journal, found, keep }.
let flow = null;

const MIN_PASSPHRASE = 8;

export function setUp(pageNode) {
  page = pageNode;
}

// Start the first-run setup. `done` runs once the seed is sealed.
export function startSetup(done) {
  state.setupOpen = true;
  flow = { step: "welcome", words: "", done };
  draw();
}

// Protect the CLI's plain seed with a passphrase.
export function startProtect(done) {
  state.setupOpen = true;
  flow = { step: "protect", words: "", done };
  draw();
}

function draw() {
  const steps = {
    welcome,
    show: showWords,
    restore,
    importWords,
    importDevices,
    importPassphrase,
    passphrase,
    protect,
    reset,
  };
  const view = el("div", "setup-page");
  view.append(...steps[flow.step]());
  page.replaceChildren(view);
  view.querySelector("input, textarea")?.focus();
}

function go(step) {
  flow.step = step;
  draw();
}

function welcome() {
  return [
    el("h1", "", "Welcome"),
    el("p", "", "All your keys come from one secret: 24 words. Write them on paper and keep them safe. With them you can get everything back on a new computer."),
    buttonRow([
      ["Make a new identity", () => act(makeWords()), "send"],
      ["Import from a web client", () => go("importWords"), "send"],
    ]),
    buttonRow([["Restoring this app's 24 words? Start here.", () => go("restore"), "link quiet"]]),
  ];
}

// Import, 1 of 3: the words from the website, and the journal's link.
function importWords() {
  const words = el("textarea", "text-box");
  words.rows = 4;
  words.placeholder = "Your 24 words, in order";
  words.value = flow.words;
  words.addEventListener("input", () => {
    flow.words = words.value;
  });
  const link = el("input", "text-box");
  link.placeholder = "jrnl:…";
  link.value = flow.link ?? "";
  link.addEventListener("input", () => {
    flow.link = link.value;
  });
  // One fetch at a time: a second click would find sync busy.
  let fetching = false;
  const next = async () => {
    if (fetching) return;
    const count = flow.words.trim().split(/\s+/).filter(Boolean).length;
    if (count !== 24) return hooks.report(`That's ${count} words; a seed has 24.`);
    if (!(flow.link ?? "").trim()) return hooks.report("Paste the journal's link too.");
    hooks.report("Fetching the journal…");
    fetching = true;
    try {
      flow.journal = await api.importFetch(flow.link);
      flow.found = await api.importFind(flow.journal, flow.words);
    } finally {
      fetching = false;
    }
    flow.keep = new Set();
    go("importDevices");
  };
  return [
    el("h1", "", "Import from a web client"),
    el("p", "", "Type the 24 words you got when you signed up on the website."),
    words,
    el("p", "", "And the journal's link. On the website, the journal's page shows it as its app link."),
    link,
    buttonRow([
      ["Next", () => act(next()), "send"],
      ["Back", () => go("welcome"), "link"],
    ]),
  ];
}

// Import, 2 of 3: is this you, and which devices to keep.
function importDevices() {
  const who = el("p", "person");
  who.append(sigil(flow.found.sigil), " ", el("b", "", flow.found.name));
  const lines = [
    el("h1", "", "Is this you?"),
    who,
    el("p", "", "This computer becomes one of your devices. Your others are below. Tick the ones to keep; the rest are turned off."),
  ];
  for (const device of flow.found.devices) {
    const box = el("input");
    box.type = "checkbox";
    box.checked = flow.keep.has(device.cert);
    box.addEventListener("change", () => {
      if (box.checked) flow.keep.add(device.cert);
      else flow.keep.delete(device.cert);
    });
    const row = el("label", "choice");
    row.append(box, el("span", "", `Keep ${device.label} (${device.kind})`));
    lines.push(row);
  }
  lines.push(el("p", "quiet hint", "A kept browser still writes until its pairing runs out, but can't renew it. Pair it from this app to keep it going."));
  lines.push(buttonRow([
    ["Next", () => go("importPassphrase"), "send"],
    ["Back", () => go("importWords"), "link"],
  ]));
  return lines;
}

// Import, 3 of 3: lock the seed here, and bring the identity in.
function importPassphrase() {
  const save = async (secret) => {
    hooks.report("Importing…");
    await api.importFinish(flow.journal, flow.words, secret, [...flow.keep]);
    hooks.report("Imported. You are the same person, now in this app.");
    finish();
  };
  return [
    el("h1", "", "Pick a passphrase"),
    el("p", "", "Your seed is locked with it on this computer. You type it when you start or join a journal, or change your name. If you forget it, your 24 words get you back in."),
    ...passphraseFields(save, "Import"),
    buttonRow([["Back", () => go("importDevices"), "link"]]),
  ];
}

async function makeWords() {
  flow.words = await api.newSeedWords();
  go("show");
}

function showWords() {
  return [
    el("h1", "", "Your 24 words"),
    el("p", "", "Save these somewhere safe: on paper, or in a password manager. They are the only way back in if this computer is lost. You can see them again later on your own page, with your passphrase."),
    wordList(flow.words),
    buttonRow([
      ["I've saved them", () => go("passphrase"), "send"],
      ["Copy", () => act(copyWords(flow.words)), "link"],
      ["Back", () => go("welcome"), "link"],
    ]),
  ];
}

// The words as one line, easy to select, copy, or write down.
export function wordList(words) {
  return el("p", "seed-words", words);
}

export async function copyWords(words) {
  await copyText(words, "Copied. Paste them somewhere safe, then clear your clipboard.");
}

// Copy to the clipboard, and say how it went.
export async function copyText(text, said) {
  try {
    await navigator.clipboard.writeText(text);
    hooks.report(said);
  } catch {
    hooks.report("Couldn't copy. Select the text and copy it yourself.");
  }
}

function restore() {
  const box = el("textarea", "text-box");
  box.rows = 4;
  box.placeholder = "Your 24 words, in order";
  box.addEventListener("input", () => {
    flow.words = box.value;
  });
  const next = () => {
    const count = flow.words.trim().split(/\s+/).filter(Boolean).length;
    if (count !== 24) return hooks.report(`That's ${count} words; a seed has 24.`);
    go("passphrase");
  };
  return [
    el("h1", "", "Restore your seed"),
    el("p", "", "Type or paste your 24 words."),
    box,
    buttonRow([
      ["Next", next, "send"],
      ["Back", () => go("welcome"), "link"],
    ]),
  ];
}

// Two boxes for a passphrase; `save(passphrase)` runs when they match.
function passphraseFields(save, label) {
  const first = secretBox("Passphrase");
  const second = secretBox("The same again");
  const send = () => {
    if (first.value.length < MIN_PASSPHRASE) {
      return hooks.report(`Use at least ${MIN_PASSPHRASE} characters. A few words work well.`);
    }
    if (first.value !== second.value) return hooks.report("The two don't match.");
    act(save(first.value));
  };
  second.addEventListener("keydown", (event) => {
    if (event.key === "Enter") send();
  });
  return [first, second, showToggle([first, second]), buttonRow([[label, send, "send"]])];
}

function passphrase() {
  const save = async (secret) => {
    await api.saveSeed(flow.words, secret);
    finish();
  };
  return [
    el("h1", "", "Pick a passphrase"),
    el("p", "", "Your seed is locked with it on this computer. You type it when you start or join a journal, or change your name. If you forget it, your 24 words get you back in."),
    ...passphraseFields(save, "Lock my seed"),
  ];
}

function protect() {
  const save = async (secret) => {
    await api.protectSeed(secret);
    finish();
  };
  return [
    el("h1", "", "Protect your seed"),
    el("p", "", "This seed was made by the testing tool and is stored without a lock. Pick a passphrase to lock it. The unlocked copy is then removed, and the testing tool will ask you to use the app for anything that needs the seed."),
    ...passphraseFields(save, "Lock my seed"),
  ];
}

// "Forgot your passphrase?": opens the reset page, then `back()` returns
// to where you were.
export function forgotLink(back) {
  const open = () => {
    state.setupOpen = true;
    flow = { step: "reset", words: "", done: back };
    draw();
  };
  return button("link quiet", "Forgot your passphrase?", open);
}

function reset() {
  const box = el("textarea", "text-box");
  box.rows = 4;
  box.placeholder = "Your 24 words, in order";
  box.addEventListener("input", () => {
    flow.words = box.value;
  });
  const save = async (secret) => {
    await api.resetPassphrase(flow.words, secret);
    hooks.report("Your passphrase is changed.");
    finish();
  };
  return [
    el("h1", "", "Forgot your passphrase?"),
    el("p", "", "Type your 24 words, then pick a new passphrase. The words must be the ones you saved when you set up the app."),
    box,
    ...passphraseFields(save, "Save new passphrase"),
    buttonRow([["Cancel", () => finish(), "link"]]),
  ];
}

// Forget the words and carry on.
function finish() {
  const done = flow.done;
  flow = null;
  state.setupOpen = false;
  done();
}

function buttonRow(buttons) {
  const row = el("div", "form-buttons");
  for (const [label, run, kind] of buttons) row.append(button(kind, label, run));
  return row;
}

// Words shown in the backup box, until you hide them or leave.
let revealed = null;

// "Your 24 words": type your passphrase to see them again. `redraw` draws
// the page it sits on.
export function backupBox(redraw) {
  const box = el("div", "backup");
  box.append(el("h2", "", "Your 24 words"));
  if (revealed) {
    box.append(wordList(revealed));
    const hide = () => {
      revealed = null;
      redraw();
    };
    const row = el("div", "form-buttons");
    row.append(
      button("link", "Copy", () => act(copyWords(revealed))),
      button("link", "Hide", hide),
    );
    box.append(row);
    return box;
  }
  box.append(el("p", "quiet hint", "They bring back everything on a new computer. Type your passphrase to see them."));
  const row = el("div", "form-buttons");
  const secret = secretBox("Passphrase");
  const reveal = async () => {
    revealed = await api.seedWords(secret.value);
    redraw();
  };
  secret.addEventListener("keydown", (event) => {
    if (event.key === "Enter") act(reveal());
  });
  row.append(secret, showToggle([secret]), button("link", "Show my 24 words", () => act(reveal())));
  box.append(row, forgotLink(redraw));
  return box;
}

// Forget shown words, as when leaving the page.
export function hideWords() {
  revealed = null;
}
