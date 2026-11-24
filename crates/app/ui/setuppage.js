// First run: make or restore your seed, then seal it with a passphrase
// (SPEC §4.1). Also: protect the CLI's unprotected seed. The words leave
// the page's memory as soon as they are sealed.

import * as api from "./api.js";
import { button, el } from "./dom.js";
import { act, hooks } from "./hooks.js";
import { state } from "./state.js";

let page = null;
// Where we are: { step, words, done } while setting up.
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
      ["Make a new seed", () => act(makeWords()), "send"],
      ["I have my 24 words", () => go("restore"), "link"],
    ]),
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
  const first = el("input", "title-box");
  first.type = "password";
  first.placeholder = "Passphrase";
  const second = el("input", "title-box");
  second.type = "password";
  second.placeholder = "The same again";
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
  return [first, second, buttonRow([[label, send, "send"]])];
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
  const secret = el("input", "title-box");
  secret.type = "password";
  secret.placeholder = "Passphrase";
  const reveal = async () => {
    revealed = await api.seedWords(secret.value);
    redraw();
  };
  secret.addEventListener("keydown", (event) => {
    if (event.key === "Enter") act(reveal());
  });
  row.append(secret, button("link", "Show my 24 words", () => act(reveal())));
  box.append(row, forgotLink(redraw));
  return box;
}

// Forget shown words, as when leaving the page.
export function hideWords() {
  revealed = null;
}
