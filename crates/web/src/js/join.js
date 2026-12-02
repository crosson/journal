// The join page for a web invite link (SPEC §4.4). The secret is in the
// part after "#", which browsers never send. It offers: join as you, if
// this browser signed up here; sign up here; or the app link to paste.

import { fromHex } from "./keys.js";
import { joinAs, signedUpAs } from "./joinas.js";
import { start as startSignup } from "./signup.js";
import { loadKey, say, text, who } from "../web.js";

const box = document.getElementById("join");
if (box) start(box);

let joining = false;

async function start(box) {
  const where = box.dataset;
  const invite = readInvite();
  if (!invite) {
    say("join-problem", "This invite link is missing part of it. Ask for the link again, and copy all of it.");
    return;
  }
  text("join-app-link", `${where.appLink}&invite=${invite.secretHex}&entry=${invite.entry}`);
  document.getElementById("join-app-copy").addEventListener("click", copyAppLink);
  box.hidden = false;
  try {
    if (await loadKey(where.journal)) {
      text("join-state", "This browser already writes in this journal.");
      document.getElementById("join-done").hidden = false;
      return;
    }
    const signed = await signedUpAs(where, "join-problem");
    if (signed) {
      offerJoinAs(where, signed, invite);
      return;
    }
    const signUp = document.getElementById("join-new");
    if (!signUp) return;
    signUp.hidden = false;
    document.getElementById("join-signup").addEventListener("click", () => {
      signUp.hidden = true;
      document.getElementById("join-app").hidden = true;
      startSignup(document.getElementById("signup"), invite);
    });
  } catch (error) {
    say("join-problem", "This browser can't keep keys here. Joining needs a recent browser and an https:// site.");
  }
}

function offerJoinAs(where, signed, invite) {
  const button = document.getElementById("join-as-button");
  button.textContent = `Join as ${who(signed.person)}`;
  document.getElementById("join-as").hidden = false;
  button.addEventListener("click", async () => {
    if (joining) return;
    joining = true;
    button.disabled = true;
    document.getElementById("join-problem").hidden = true;
    text("join-state", "Joining…");
    try {
      const done = await joinAs(where, signed, invite);
      text("join-state", done.held ? "Joined. A moderator lets you in before you show." : "Joined.");
      document.getElementById("join-as").hidden = true;
      document.getElementById("join-done").hidden = false;
    } catch (error) {
      text("join-state", "");
      say("join-problem", error.message);
      button.disabled = false;
    } finally {
      joining = false;
    }
  });
}

// From "#invite=<secret>&entry=<invite entry>", or null if it isn't there.
function readInvite() {
  const parts = new URLSearchParams(location.hash.slice(1));
  const secretHex = parts.get("invite") || "";
  const entry = parts.get("entry") || "";
  if (!/^[0-9a-f]{64}$/.test(secretHex) || !/^[0-9a-f]{66}$/.test(entry)) return null;
  return { secret: fromHex(secretHex), secretHex, entry };
}

async function copyAppLink() {
  const link = document.getElementById("join-app-link").textContent;
  try {
    await navigator.clipboard.writeText(link);
    text("join-state", "Copied. Paste it into the app's Join box.");
  } catch (error) {
    text("join-state", "This browser wouldn't copy it. Select the link and copy it yourself.");
  }
}
