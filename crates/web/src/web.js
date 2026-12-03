// Pairing this browser with your app, and writing with it (SPEC §4.4).
// A module: signup.js uses some of these.
// The key is made so it can't be copied out, and stays in this browser's
// own storage. Only textContent is ever set: nothing from the site is
// read as HTML.

const EVERY_MS = 5000;
const WAIT_MS = 15 * 60 * 1000;

const pairBox = document.getElementById("pair");
if (pairBox) startPairing(pairBox);
const writeForm = document.getElementById("write");
if (writeForm) startWriting(writeForm);
const entryBox = document.getElementById("entry");
if (entryBox) startEntry(entryBox);

// ---- Pairing ----

async function startPairing(box) {
  const journal = box.dataset.journal;
  let pair;
  try {
    pair = await loadKey(journal);
    if (!pair) pair = await makeKey(journal);
  } catch (error) {
    say("pair-problem", "This browser can't make a key here. Pairing needs a recent browser and an https:// site.");
    return;
  }
  const hex = await publicHex(pair);
  box.hidden = false;
  const first = await askKey(box.dataset.base, journal, hex, "pair-problem");
  if (first) show(box, hex, first);
}

function show(box, hex, found) {
  // Before the yes, the key's own picture, to match in the app. After it,
  // the person this browser writes as.
  const paired = found.state === "paired";
  drawSigil(document.getElementById("pair-sigil"), paired ? found.person.sigil : found.key_sigil);
  text("pair-key-name", paired ? who(found.person) : found.key_name);
  const waiting = found.state === "waiting";
  document.getElementById("pair-code-part").hidden = !waiting;
  document.getElementById("pair-again").hidden = found.state === "paired" || waiting;
  if (waiting) {
    const code = `jrnl-pair:${box.dataset.journal}?key=${hex}&site=${encodeURIComponent(box.dataset.site)}`;
    document.getElementById("pair-code").value = code;
    text("pair-state", "Waiting for your app to say yes…");
    keepAsking(box, hex);
  } else if (found.state === "paired") {
    text("pair-state", `Paired. This browser posts as you, above, until ${dateText(found.expires)}.`);
  } else if (found.state === "ran_out") {
    text("pair-state", "This browser's pairing ran out. Start over to pair it again.");
  } else {
    text("pair-state", "This browser was turned off in your app. Start over to pair it again.");
  }
}

function keepAsking(box, hex) {
  const until = Date.now() + WAIT_MS;
  const timer = setInterval(async () => {
    if (Date.now() > until) {
      clearInterval(timer);
      text("pair-state", "Stopped waiting. Reload the page to check again.");
      return;
    }
    const found = await askKey(box.dataset.base, box.dataset.journal, hex, "pair-problem");
    if (found && found.state !== "waiting") {
      clearInterval(timer);
      show(box, hex, found);
    }
  }, EVERY_MS);
}

// The sigil as two SVG paths: the tile, then the filled cells.
function drawSigil(svg, sigil) {
  const [tile, cells] = svg.querySelectorAll("path");
  tile.setAttribute("fill", sigil.tile);
  cells.setAttribute("fill", sigil.fill);
  cells.setAttribute("d", sigil.cells);
}

document.getElementById("pair-copy")?.addEventListener("click", () => {
  const code = document.getElementById("pair-code");
  code.select();
  navigator.clipboard?.writeText(code.value);
});

document.getElementById("pair-again")?.addEventListener("click", async () => {
  await forgetKey(pairBox.dataset.journal);
  location.reload();
});

// ---- Writing ----

async function startWriting(form) {
  const journal = form.dataset.journal;
  let pair;
  try {
    pair = await loadKey(journal);
  } catch (error) {
    say("write-problem", "This browser can't keep keys here. Writing needs a recent browser and an https:// site.");
    return;
  }
  if (!pair) {
    unpaired("write", "This browser isn't paired with this journal yet.");
    return;
  }
  const hex = await publicHex(pair);
  let found = await askKey(form.dataset.base, journal, hex, "write-problem");
  if (await renewIfDue(form.dataset, hex, found)) {
    found = await askKey(form.dataset.base, journal, hex, "write-problem");
  }
  if (!found) return;
  if (found.state !== "paired") {
    unpaired("write", "This browser's pairing ran out or was turned off.");
    return;
  }
  text("write-who", `Writing as ${who(found.person)}.`);
  form.hidden = false;
  form.addEventListener("submit", (event) => {
    event.preventDefault();
    send(form, pair, hex);
  });
}

// `page` is "write" or "entry": the start of the page's element IDs.
export function unpaired(page, why) {
  text(`${page}-unpaired-why`, why);
  document.getElementById(`${page}-unpaired`).hidden = false;
}

let sending = false;

async function send(form, pair, hex) {
  if (sending) return;
  sending = true;
  const button = document.getElementById("write-send");
  button.disabled = true;
  document.getElementById("write-problem").hidden = true;
  text("write-state", "Sending…");
  try {
    const done = await sendWords(form, pair, hex);
    text("write-state", done.held ? "Sent. It shows once a moderator lets it through." : "Sent.");
    if (!done.held) location.assign(done.next);
  } catch (error) {
    text("write-state", "");
    say("write-problem", error.message);
  } finally {
    sending = false;
    button.disabled = false;
  }
}

function sendWords(form, pair, hex) {
  const where = form.dataset;
  const ask = { text: field("write-text") };
  if (where.topic) {
    ask.topic = where.topic;
    ask.title = field("write-title");
  } else {
    ask.post = where.post;
  }
  const nextFor = (id) => (where.topic ? `${where.base}/j/${where.journal}/p/${id}` : where.back);
  return writeEntry(where, pair, hex, ask, nextFor);
}

// Prepare, check, sign, hand in. `where` has the site's base and the
// journal; `nextFor(id)` is the page to go to after. Resolves to
// { held, next }.
export async function writeEntry(where, pair, hex, what, nextFor) {
  const journal = where.journal;
  let chain = await loadChain(journal);
  // Something signed before and not settled: settle it first. If it goes
  // in, that was this same entry, sent again.
  if (chain.sent) {
    const went = await settle(where, chain);
    if (went.ok) return went;
    if (!went.dropped) throw new Error(went.why);
    chain = await loadChain(journal);
  }
  const ask = { ...what, key: hex, last: chain.last ? chain.last.id : null };
  const answer = await postJson(where, "prepare", ask);
  if (!answer.ok) throw new Error(await whyNot(answer));
  const made = await answer.json();
  // Never sign an entry that doesn't come right after our last one.
  const seq = chain.last ? chain.last.seq + 1 : 0;
  const prev = chain.last ? chain.last.id : null;
  if (made.seq !== seq || made.prev !== prev || !/^[0-9a-f]{66}$/.test(made.id)) {
    throw new Error("The site's answer doesn't follow this browser's last post, so it wasn't signed. Please try again later.");
  }
  const signature = await signEntry(pair, made.id);
  const next = nextFor(made.id);
  chain.sent = { id: made.id, seq: made.seq, entry: made.entry + signature, body: made.body, next };
  await saveChain(journal, chain);
  const went = await settle(where, chain);
  if (!went.ok) throw new Error(went.why);
  return went;
}

// Hand in the signed entry kept as sent, and remember how it went.
async function settle(where, chain) {
  const journal = where.journal;
  const sent = chain.sent;
  let answer;
  try {
    answer = await postJson(where, "send", { entry: sent.entry, body: sent.body });
  } catch (error) {
    return { ok: false, dropped: false, why: "The site didn't answer. Please send again in a while." };
  }
  if (answer.ok) {
    const found = await answer.json();
    await saveChain(journal, { last: { id: sent.id, seq: sent.seq }, sent: null });
    return { ok: true, held: found.held === true, next: sent.next };
  }
  const why = await whyNot(answer);
  const code = answer.code;
  // Refused for good: it never went in, so drop it, as the app does.
  if (code === "refused" || code === "bad" || code === "not_paired") {
    await saveChain(journal, { last: chain.last, sent: null });
    return { ok: false, dropped: true, why };
  }
  return { ok: false, dropped: false, why };
}

export async function postJson(where, what, body) {
  return fetch(`${where.base}/j/${where.journal}/${what}`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
  });
}

// The site's reason, in its own words. Remembers its code on the answer.
export async function whyNot(answer) {
  try {
    const problem = await answer.json();
    answer.code = problem.code;
    const why = String(problem.why);
    return why.charAt(0).toUpperCase() + why.slice(1) + ".";
  } catch (error) {
    return "Something went wrong. Please try again later.";
  }
}

// An entry's signature covers a fixed label, then its ID (SPEC §13.1).
export async function signEntry(pair, idHex) {
  const label = new TextEncoder().encode("jrnl entry v1\u0000");
  const id = fromHex(idHex);
  const message = new Uint8Array(label.length + id.length);
  message.set(label);
  message.set(id, label.length);
  const signature = await crypto.subtle.sign({ name: "Ed25519" }, pair.privateKey, message);
  return toHex(new Uint8Array(signature));
}

function field(id) {
  return document.getElementById(id).value;
}

// ---- One post or comment: the app's "…" menu, and the star ----

async function startEntry(box) {
  const where = box.dataset;
  let pair;
  try {
    pair = await loadKey(where.journal);
  } catch (error) {
    say("entry-problem", "This browser can't keep keys here. Writing needs a recent browser and an https:// site.");
    return;
  }
  if (!pair) {
    unpaired("entry", "This browser isn't paired with this journal yet.");
    return;
  }
  const hex = await publicHex(pair);
  const post = where.kind === "post" ? where.entry : null;
  let found = await askKey(where.base, where.journal, hex, "entry-problem", post);
  if (await renewIfDue(where, hex, found)) {
    found = await askKey(where.base, where.journal, hex, "entry-problem", post);
  }
  if (!found) return;
  if (found.state !== "paired") {
    unpaired("entry", "This browser's pairing ran out or was turned off.");
    return;
  }
  text("entry-who", `Writing as ${who(found.person)}.`);
  box.hidden = false;
  const entry = { where, pair, hex, starred: found.starred === true, mine: found.person.id === where.author };
  // "☆ Star" or "Unstar" under a post: do it, unless done already, and go
  // straight back. After a star, the post shows "★ Starred · Unstar".
  if (where.star) {
    const on = where.star === "on";
    const back = on ? `${where.back}?starred=1` : where.back;
    if (entry.starred === on) location.replace(back);
    else act(entry, { post: where.entry, star: on }, back);
    return;
  }
  showMenu(entry);
  const form = document.getElementById("edit");
  form?.addEventListener("submit", (event) => {
    event.preventDefault();
    save(entry);
  });
  document.getElementById("edit-cancel")?.addEventListener("click", () => {
    form.hidden = true;
    showMenu(entry);
  });
}

// Star or Unstar (posts only), then Edit and Delete if it is yours, then
// Close: the app's choices, in its order.
function showMenu(entry) {
  const where = entry.where;
  const menu = document.getElementById("entry-menu");
  menu.replaceChildren();
  menu.hidden = false;
  if (where.kind === "post") {
    const on = entry.starred;
    menu.append(choice(on ? "Unstar" : "Star", () => act(entry, { post: where.entry, star: !on })));
  }
  if (entry.mine && where.editable === "1") menu.append(choice("Edit", () => startEdit()));
  if (entry.mine && where.deleted !== "1") menu.append(choice("Delete", () => askDelete(entry)));
  if (menu.children.length === 0) {
    menu.append(document.createTextNode("Only the person who wrote this can change it. "));
  }
  menu.append(closeLink(where.back, "Close"));
}

function startEdit() {
  document.getElementById("entry-menu").hidden = true;
  document.getElementById("edit").hidden = false;
  document.getElementById("edit-text").focus();
}

function askDelete(entry) {
  const menu = document.getElementById("entry-menu");
  menu.replaceChildren(
    document.createTextNode("Delete this for good? "),
    choice("Delete", () => act(entry, { delete: entry.where.entry }), "danger"),
    choice("Keep", () => showMenu(entry), "quiet"),
  );
}

function save(entry) {
  const ask = { edit: entry.where.entry, text: field("edit-text") };
  if (entry.where.kind === "post") ask.title = field("edit-title");
  act(entry, ask);
}

let acting = false;

// Write one entry, then go back to the post, or to `back` if given.
async function act(entry, ask, back) {
  if (acting) return;
  acting = true;
  document.getElementById("entry-problem").hidden = true;
  text("entry-state", "Sending…");
  try {
    const done = await writeEntry(entry.where, entry.pair, entry.hex, ask, () => back || entry.where.back);
    text("entry-state", done.held ? "Sent. It shows once a moderator lets it through." : "Sent.");
    if (!done.held) location.assign(done.next);
  } catch (error) {
    text("entry-state", "");
    say("entry-problem", error.message);
    // Keep the edit box open, so the words aren't lost.
    if (document.getElementById("edit")?.hidden !== false) showMenu(entry);
  } finally {
    acting = false;
  }
}

function choice(label, pick, kind) {
  const button = document.createElement("button");
  button.type = "button";
  button.className = kind ? `link ${kind}` : "link";
  button.textContent = label;
  button.addEventListener("click", pick);
  return button;
}

function closeLink(href, label) {
  const link = document.createElement("a");
  link.href = href;
  link.className = "quiet";
  link.textContent = label;
  return link;
}

// ---- Renewing a signed-up browser's cert ----

const RENEW_WITHIN_MS = 15 * 24 * 60 * 60 * 1000;

// A browser that signed up here renews its 30-day cert when 15 days or
// fewer are left, or once it ran out (SPEC §4.4). Its root key signs. A
// paired browser is renewed from the app instead. True if renewed.
export async function renewIfDue(where, hex, found) {
  if (!found || !found.person || !found.expires) return false;
  const due = found.state === "ran_out" || (found.state === "paired" && found.expires - Date.now() <= RENEW_WITHIN_MS);
  if (!due) return false;
  try {
    const me = await loadMe();
    if (!me || me.identity !== found.person.id || (await publicHex(me.device)) !== hex) return false;
    // One signed before and not settled: settle it first.
    if (me.sent && !(await handInRenewal(where, me))) return false;
    const ask = { identity: me.identity, device: hex, last: me.log.id };
    const answer = await postJson(where, "renew", ask);
    if (!answer.ok) return false;
    const made = await answer.json();
    // Never sign one that doesn't come right after the log's last entry.
    if (made.seq !== me.log.seq + 1 || made.prev !== me.log.id || !/^[0-9a-f]{66}$/.test(made.id)) return false;
    const signature = await signEntry({ privateKey: me.root }, made.id);
    me.sent = { id: made.id, seq: made.seq, entry: made.entry + signature };
    await saveMe(me);
    return await handInRenewal(where, me);
  } catch (error) {
    return false;
  }
}

// Hand in the renewal kept as sent. In: it becomes the log's last entry.
// Refused for good: drop it. Otherwise keep it for next time.
async function handInRenewal(where, me) {
  const answer = await postJson(where, "renewed", { entry: me.sent.entry });
  if (answer.ok) {
    me.log = { id: me.sent.id, seq: me.sent.seq };
    me.sent = null;
    await saveMe(me);
    return true;
  }
  await whyNot(answer);
  if (answer.code === "refused" || answer.code === "bad" || answer.code === "not_paired") {
    me.sent = null;
    await saveMe(me);
  }
  return false;
}

// ---- Shared ----

// What the site knows about this key, and whether its person starred
// `post`, if given. Null if it can't be asked.
export async function askKey(base, journal, hex, problemId, post) {
  try {
    const asking = post ? `?post=${post}` : "";
    const answer = await fetch(`${base}/j/${journal}/key/${hex}${asking}`);
    if (!answer.ok) throw new Error(String(answer.status));
    return await answer.json();
  } catch (error) {
    say(problemId, "The site didn't answer. Please try again later.");
    return null;
  }
}

export function who(person) {
  return person.display ? `${person.display} ${person.name}` : person.name;
}

export function text(id, words) {
  document.getElementById(id).textContent = words;
}

export function say(id, words) {
  text(id, words);
  document.getElementById(id).hidden = false;
}

function dateText(time) {
  return new Date(time).toLocaleDateString();
}

export function toHex(bytes) {
  return Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");
}

function fromHex(hex) {
  const bytes = new Uint8Array(hex.length / 2);
  for (let i = 0; i < bytes.length; i++) bytes[i] = parseInt(hex.substr(i * 2, 2), 16);
  return bytes;
}

export async function publicHex(pair) {
  return toHex(new Uint8Array(await crypto.subtle.exportKey("raw", pair.publicKey)));
}

// Keys live in IndexedDB, one for each journal. Beside each key: its last
// entry, and one it signed but may not have handed in yet. "me" holds
// what signing up here made: the root key, and the identity's log.
function openKeys() {
  return new Promise((done, failed) => {
    const asked = indexedDB.open("journal-keys", 3);
    asked.onupgradeneeded = (event) => {
      if (event.oldVersion < 1) asked.result.createObjectStore("keys");
      if (event.oldVersion < 2) asked.result.createObjectStore("chain");
      if (event.oldVersion < 3) asked.result.createObjectStore("me");
    };
    asked.onsuccess = () => done(asked.result);
    asked.onerror = () => failed(asked.error);
  });
}

async function withStore(name, mode, work) {
  const db = await openKeys();
  return new Promise((done, failed) => {
    const asked = work(db.transaction(name, mode).objectStore(name));
    asked.onsuccess = () => done(asked.result);
    asked.onerror = () => failed(asked.error);
  });
}

export function loadKey(journal) {
  return withStore("keys", "readonly", (keys) => keys.get(journal));
}

export function saveKey(journal, pair) {
  return withStore("keys", "readwrite", (keys) => keys.put(pair, journal));
}

export function loadMe() {
  return withStore("me", "readonly", (me) => me.get("site"));
}

export function saveMe(found) {
  return withStore("me", "readwrite", (me) => me.put(found, "site"));
}

async function makeKey(journal) {
  const pair = await crypto.subtle.generateKey({ name: "Ed25519" }, false, ["sign", "verify"]);
  await withStore("keys", "readwrite", (keys) => keys.put(pair, journal));
  return pair;
}

async function forgetKey(journal) {
  await withStore("chain", "readwrite", (chain) => chain.delete(journal));
  await withStore("keys", "readwrite", (keys) => keys.delete(journal));
}

async function loadChain(journal) {
  const found = await withStore("chain", "readonly", (chain) => chain.get(journal));
  return found || { last: null, sent: null };
}

export function saveChain(journal, chain) {
  return withStore("chain", "readwrite", (store) => store.put(chain, journal));
}
