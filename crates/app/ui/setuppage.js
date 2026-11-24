// First run: make or restore your seed, then seal it with a passphrase
// (SPEC §4.1). Also: protect the CLI's unprotected seed. The words leave
// the page's memory as soon as they are sealed.

import * as api from "./api.js";
import { button, el } from "./dom.js";
import { act, hooks } from "./hooks.js";

let page = null;
// Where we are: { step, words, asked, typed } while setting up.
let flow = null;

const MIN_PASSPHRASE = 8;

export function setUp(pageNode) {
  page = pageNode;
}

// Start the first-run setup. `done` runs once the seed is sealed.
export function startSetup(done) {
  flow = { step: "welcome", words: "", asked: [], typed: {}, done };
  draw();
}

// Protect the CLI's plain seed with a passphrase.
export function startProtect(done) {
  flow = { step: "protect", words: "", asked: [], typed: {}, done };
  draw();
}

function draw() {
  const steps = {
    welcome,
    show: showWords,
    check: checkWords,
    restore,
    passphrase,
    protect,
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
  const list = el("ol", "seed-words");
  for (const word of flow.words.split(" ")) list.append(el("li", "", word));
  return [
    el("h1", "", "Your 24 words"),
    el("p", "", "Write these down, in order, on paper. Anyone who has them can be you, so don't photograph them or keep them on this computer."),
    list,
    buttonRow([
      ["I wrote them down", () => pickChecks(), "send"],
      ["Back", () => go("welcome"), "link"],
    ]),
  ];
}

// Ask for three words, to be sure they were written down.
function pickChecks() {
  const picks = new Set();
  const random = new Uint32Array(8);
  crypto.getRandomValues(random);
  for (const n of random) {
    if (picks.size < 3) picks.add(n % 24);
  }
  flow.asked = [...picks].sort((a, b) => a - b);
  flow.typed = {};
  go("check");
}

function checkWords() {
  const parts = [
    el("h1", "", "Check your words"),
    el("p", "", "Type these words from your paper."),
  ];
  for (const at of flow.asked) {
    const label = el("label", "field");
    label.append(el("span", "quiet", `Word ${at + 1}`));
    const box = el("input", "title-box");
    box.addEventListener("input", () => {
      flow.typed[at] = box.value.trim().toLowerCase();
    });
    label.append(box);
    parts.push(label);
  }
  const check = () => {
    const words = flow.words.split(" ");
    const right = flow.asked.every((at) => flow.typed[at] === words[at]);
    if (!right) return hooks.report("One of those doesn't match. Look at your paper again.");
    go("passphrase");
  };
  parts.push(buttonRow([
    ["Check", check, "send"],
    ["Show the words again", () => go("show"), "link"],
  ]));
  return parts;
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

// Forget the words and carry on.
function finish() {
  const done = flow.done;
  flow = null;
  done();
}

function buttonRow(buttons) {
  const row = el("div", "form-buttons");
  for (const [label, run, kind] of buttons) row.append(button(kind, label, run));
  return row;
}
