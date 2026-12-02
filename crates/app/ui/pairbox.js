// Pairing a browser (SPEC §4.4): paste its code, check the picture
// matches, then say yes with your passphrase.

import * as api from "./api.js";
import { button, clear, el } from "./dom.js";
import { act, hooks } from "./hooks.js";
import { secretBox, showToggle } from "./secret.js";
import { sigil } from "./sigil.js";

export function pairBox(redraw) {
  const box = el("div", "pair");
  box.append(el("h3", "", "Pair a browser"));
  box.append(el("p", "quiet hint", "On a journal's website, choose Pair. Paste the code it shows here."));
  const code = el("input", "title-box");
  code.placeholder = "jrnl-pair:…";
  code.autocomplete = "off";
  code.spellcheck = false;
  const answer = el("div", "pair-check");
  const check = async () => {
    const shown = await api.previewPair(code.value);
    clear(answer);
    answer.append(confirmPart(code.value, shown, redraw));
  };
  const row = el("div", "form-buttons");
  row.append(code, button("send", "Check code", () => act(check())));
  box.append(row, answer);
  return box;
}

function confirmPart(code, shown, redraw) {
  const part = el("div", "renew");
  const key = el("div", "pair-key");
  key.append(sigil(shown.key_sigil, "big"), el("strong", "", shown.key_name));
  part.append(key);
  part.append(el("p", "", `Journal: ${shown.journal_name}`));
  part.append(el("p", "", `Site, as the code claims it: ${shown.site}`));
  part.append(
    el(
      "p",
      "warning-text",
      "Only go on if you made this code yourself just now, and your browser shows " +
        "the same picture and name. Saying yes lets that browser post as you in " +
        "this journal for 30 days. You can turn it off here at any time.",
    ),
  );
  const secret = secretBox("Your passphrase");
  const pair = async () => {
    await api.pairBrowser(code, secret.value);
    hooks.report("Paired. That browser can post here for 30 days.");
    redraw();
  };
  const row = el("div", "form-buttons");
  row.append(secret, showToggle([secret]), button("send", "Yes, pair it", () => act(pair())));
  part.append(row);
  return part;
}
