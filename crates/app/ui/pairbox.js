// Pairing a browser (SPEC §4.4): paste its code, check the picture
// matches, then say yes with your passphrase. And turning a device off.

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

// "Turn off" for one device: asks for your passphrase first, in place.
export function turnOffButton(device, row, redraw) {
  const start = () => {
    if (row.nextElementSibling?.classList.contains("turn-off-ask")) return;
    const ask = el("div", "renew turn-off-ask");
    ask.append(
      el(
        "p",
        "warning-text",
        `Turn off ${device.label}? It can't post as you anymore. What it already wrote stays.`,
      ),
    );
    const secret = secretBox("Your passphrase");
    const turnOff = async () => {
      await api.turnOffDevice(device.cert, secret.value);
      hooks.report(`${device.label} is turned off.`);
      redraw();
    };
    const buttons = el("div", "form-buttons");
    buttons.append(
      secret,
      showToggle([secret]),
      button("send", "Turn off", () => act(turnOff())),
      button("link", "Cancel", () => ask.remove()),
    );
    ask.append(buttons);
    row.after(ask);
  };
  return button("link", "Turn off", start);
}
