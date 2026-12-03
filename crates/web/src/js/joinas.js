// Joining another journal on this site as the person this browser signed
// up as (SPEC §4.4). Its web cert covers every journal, so only the join
// is new, signed by its device key, with an invite's proof if it has one.

import { inviteKey, signInvite } from "./keys.js";
import { askKey, loadMe, publicHex, renewIfDue, saveKey, writeEntry } from "../web.js";

// Who this browser signed up as here: { me, hex, person }, or null if it
// didn't, or its cert can't be used.
export async function signedUpAs(where, problemId) {
  const me = await loadMe();
  if (!me) return null;
  const hex = await publicHex(me.device);
  let found = await askKey(where.base, where.journal, hex, problemId);
  if (await renewIfDue(where, hex, found)) found = await askKey(where.base, where.journal, hex, problemId);
  if (!found || found.state !== "paired") return null;
  return { me, hex, person: found.person };
}

// Join `where.journal`. `invite` is { entry, secret } or null. Resolves to
// { held, next } like any write.
export async function joinAs(where, signed, invite) {
  const ask = { join: true };
  if (invite) {
    ask.invite = invite.entry;
    ask.invite_sig = await signInvite(await inviteKey(invite.secret), where.journal, signed.me.identity);
  }
  const back = `${where.base}/j/${where.journal}`;
  const done = await writeEntry(where, signed.me.device, signed.hex, ask, () => back);
  await saveKey(where.journal, signed.me.device);
  return done;
}
