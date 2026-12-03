// Signing up here, with no app (SPEC §4.4). The 24 words and the keys are
// made in this browser; the site prepares the new identity and its web
// cert, then the join, which may carry an invite; this page signs them and
// hands them in. The words are never sent or kept.

import { importRoot, inviteKey, newSeed, nextRootHash, rootSecret, seedToWords, signInvite, toHex } from "./keys.js";
import { joinAs, signedUpAs } from "./joinas.js";
import {
  askKey, loadKey, loadMe, postJson, publicHex, saveChain, saveKey, saveMe, say, signEntry, text, who, whyNot,
} from "../web.js";

const box = document.getElementById("signup");
// The join page starts it, with an invite.
if (box && !box.dataset.invited) start(box, null);

let seed = null;
let busy = false;

// `invite` is { entry, secret } from an invite link, or null.
export async function start(box, invite) {
  const where = box.dataset;
  try {
    if (await loadKey(where.journal)) {
      say("signup-problem", "This browser already has a key for this journal. \"Post from this browser\" shows who it writes as.");
      return;
    }
    // Signed up here already: one identity for the whole site.
    const signed = await signedUpAs(where, "signup-problem");
    if (signed) {
      offerJoinAs(box, where, signed, invite);
      return;
    }
    if (await loadMe()) {
      say("signup-problem", "This browser signed up on this site, but its pairing ran out or was turned off.");
      return;
    }
  } catch (error) {
    say("signup-problem", "This browser can't keep keys here. Signing up needs a recent browser and an https:// site.");
    return;
  }
  box.hidden = false;
  document.getElementById("signup-make").addEventListener("click", makeWords);
  document.getElementById("signup-copy").addEventListener("click", copyWords);
  document.getElementById("signup-saved").addEventListener("click", () => signUp(where, invite));
}

function offerJoinAs(box, where, signed, invite) {
  box.hidden = false;
  document.getElementById("signup-start").hidden = true;
  const row = document.getElementById("signup-as");
  const button = document.getElementById("signup-as-button");
  button.textContent = `Join as ${who(signed.person)}`;
  row.hidden = false;
  button.addEventListener("click", async () => {
    if (busy) return;
    busy = true;
    button.disabled = true;
    document.getElementById("signup-problem").hidden = true;
    text("signup-state", "Joining…");
    try {
      const done = await joinAs(where, signed, invite);
      text("signup-state", done.held ? "Joined. A moderator lets you in before you show." : "Joined.");
      row.hidden = true;
      document.getElementById("signup-done").hidden = false;
    } catch (error) {
      text("signup-state", "");
      say("signup-problem", error.message);
      button.disabled = false;
    } finally {
      busy = false;
    }
  });
}

function makeWords() {
  seed = newSeed();
  text("signup-seed", seedToWords(seed));
  document.getElementById("signup-start").hidden = true;
  document.getElementById("signup-words").hidden = false;
}

async function copyWords() {
  try {
    await navigator.clipboard.writeText(seedToWords(seed));
    text("signup-state", "Copied. Paste them somewhere safe, then clear your clipboard.");
  } catch (error) {
    text("signup-state", "This browser wouldn't copy them. Select the words and copy them yourself.");
  }
}

async function signUp(where, invite) {
  if (busy || !seed) return;
  busy = true;
  const saved = document.getElementById("signup-saved");
  saved.disabled = true;
  document.getElementById("signup-problem").hidden = true;
  text("signup-state", "Signing up…");
  try {
    await join(where, invite);
  } catch (error) {
    text("signup-state", "");
    say("signup-problem", error.message);
    saved.disabled = false;
  } finally {
    busy = false;
  }
}

async function join(where, invite) {
  const root = await rootKey(0);
  // Root key 1 is only needed for its hash, the pre-rotation promise.
  const next = await rootKey(1);
  const device = await crypto.subtle.generateKey({ name: "Ed25519" }, false, ["sign", "verify"]);
  const deviceHex = await publicHex(device);
  const keys = { root: toHex(root.publicKey), next_root_hash: nextRootHash(next.publicKey), device: deviceHex };
  const answer = await postJson(where, "signup", keys);
  if (!answer.ok) throw new Error(await whyNot(answer));
  const made = await answer.json();
  // The join comes second: an invite's signature names the new identity.
  const admitAsk = { identity: made.inception && made.inception.id, device: deviceHex };
  if (invite) {
    admitAsk.invite = invite.entry;
    admitAsk.invite_sig = await signInvite(await inviteKey(invite.secret), where.journal, admitAsk.identity);
  }
  const admitAnswer = await postJson(where, "admit", admitAsk);
  if (!admitAnswer.ok) throw new Error(await whyNot(admitAnswer));
  made.admit = await admitAnswer.json();
  if (!inOrder(made)) throw new Error("The site's answer looks wrong, so nothing was signed. Please try again later.");
  const signed = {
    inception: made.inception.entry + (await signEntry(root, made.inception.id)),
    cert: made.cert.entry + (await signEntry(root, made.cert.id)),
    admit: made.admit.entry + (await signEntry(device, made.admit.id)),
  };
  const went = await postJson(where, "join", signed);
  if (!went.ok) throw new Error(await whyNot(went));
  const joined = await went.json();
  await saveKey(where.journal, device);
  await saveChain(where.journal, { last: { id: made.admit.id, seq: made.admit.seq }, sent: null });
  await saveMe({ root: root.privateKey, device, identity: joined.identity, log: { id: made.cert.id, seq: made.cert.seq } });
  forgetWords();
  const found = await askKey(where.base, where.journal, deviceHex, "signup-problem");
  const as = found && found.person ? ` You write here as ${who(found.person)}.` : "";
  text("signup-state", `Signed up.${as}`);
  document.getElementById("signup-done").hidden = false;
}

async function rootKey(number) {
  const secret = rootSecret(seed, 0, number);
  try {
    return await importRoot(secret);
  } finally {
    secret.fill(0);
  }
}

// The cert comes right after the inception, and the join starts this
// device's chain.
function inOrder(made) {
  const id = /^[0-9a-f]{66}$/;
  const parts = [made.inception, made.cert, made.admit];
  return parts.every((part) => part && id.test(part.id))
    && made.inception.seq === 0 && made.inception.prev === null
    && made.cert.seq === 1 && made.cert.prev === made.inception.id
    && made.admit.seq === 0 && made.admit.prev === null;
}

function forgetWords() {
  seed.fill(0);
  seed = null;
  text("signup-seed", "");
  document.getElementById("signup-words").hidden = true;
}
