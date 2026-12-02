// Making an invite here, as in the app (SPEC §4.4, §6.6). The secret is
// made in this browser and goes only into the link; the site gets the
// invite key's public half.

import { inviteKey, newInviteSecret, toHex } from "./keys.js";
import { askKey, loadKey, publicHex, renewIfDue, say, text, unpaired, who, writeEntry } from "../web.js";

const box = document.getElementById("invite");
if (box) start(box);

let making = false;

async function start(box) {
  const where = box.dataset;
  let pair;
  try {
    pair = await loadKey(where.journal);
  } catch (error) {
    say("invite-problem", "This browser can't keep keys here. Inviting needs a recent browser and an https:// site.");
    return;
  }
  if (!pair) {
    unpaired("invite", "This browser doesn't write in this journal yet.");
    return;
  }
  const hex = await publicHex(pair);
  let found = await askKey(where.base, where.journal, hex, "invite-problem");
  if (await renewIfDue(where, hex, found)) found = await askKey(where.base, where.journal, hex, "invite-problem");
  if (!found) return;
  if (found.state !== "paired") {
    unpaired("invite", "This browser's pairing ran out or was turned off.");
    return;
  }
  text("invite-who", `Inviting as ${who(found.person)}.`);
  box.hidden = false;
  document.getElementById("invite-make").addEventListener("click", () => make(where, pair, hex));
  document.getElementById("invite-copy").addEventListener("click", copyLink);
}

async function make(where, pair, hex) {
  if (making) return;
  making = true;
  const button = document.getElementById("invite-make");
  button.disabled = true;
  document.getElementById("invite-problem").hidden = true;
  text("invite-state", "Making an invite…");
  const secret = newInviteSecret();
  try {
    const key = await inviteKey(secret);
    const uses = Number(document.getElementById("invite-uses").value);
    let entry = null;
    const ask = { invite_pub: toHex(key.publicKey), uses };
    const done = await writeEntry(where, pair, hex, ask, (id) => {
      entry = id;
      return location.href;
    });
    // Something signed earlier went in first, not this invite.
    if (!entry) throw new Error("Something you wrote earlier was sent first. Please make the invite again.");
    if (done.held) throw new Error("The invite waits for a moderator, so it doesn't work yet.");
    const link = `${where.public}${where.base}/j/${where.journal}/join#invite=${toHex(secret)}&entry=${entry}`;
    text("invite-link", link);
    document.getElementById("invite-made").hidden = false;
    text("invite-state", "");
  } catch (error) {
    text("invite-state", "");
    say("invite-problem", error.message);
  } finally {
    secret.fill(0);
    making = false;
    button.disabled = false;
  }
}

async function copyLink() {
  const link = document.getElementById("invite-link").textContent;
  try {
    await navigator.clipboard.writeText(link);
    text("invite-state", "Copied. Send it to the people you invite.");
  } catch (error) {
    text("invite-state", "This browser wouldn't copy it. Select the link and copy it yourself.");
  }
}
