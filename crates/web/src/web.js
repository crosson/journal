// Pairing this browser with your app (SPEC §4.4). The key is made so it
// can't be copied out, and stays in this browser's own storage.

const EVERY_MS = 5000;
const WAIT_MS = 15 * 60 * 1000;

const box = document.getElementById("pair");
if (box) startPairing(box);

async function startPairing(box) {
  const journal = box.dataset.journal;
  let pair;
  try {
    pair = await loadKey(journal);
    if (!pair) pair = await makeKey(journal);
  } catch (error) {
    say("This browser can't make a key here. Pairing needs a recent browser and an https:// site.");
    return;
  }
  const hex = await publicHex(pair);
  box.hidden = false;
  const first = await ask(box, hex);
  if (first) show(box, hex, first);
}

// What the site knows about this key. Null if it can't be asked.
async function ask(box, hex) {
  try {
    const answer = await fetch(`${box.dataset.base}/j/${box.dataset.journal}/key/${hex}`);
    if (!answer.ok) throw new Error(String(answer.status));
    return await answer.json();
  } catch (error) {
    say("The site didn't answer. Please try again later.");
    return null;
  }
}

function show(box, hex, found) {
  drawSigil(document.getElementById("pair-sigil"), found.key_sigil);
  text("pair-key-name", found.key_name);
  const waiting = found.state === "waiting";
  document.getElementById("pair-code-part").hidden = !waiting;
  document.getElementById("pair-again").hidden = found.state === "paired" || waiting;
  if (waiting) {
    const code = `jrnl-pair:${box.dataset.journal}?key=${hex}&site=${encodeURIComponent(box.dataset.site)}`;
    document.getElementById("pair-code").value = code;
    text("pair-state", "Waiting for your app to say yes…");
    keepAsking(box, hex);
  } else if (found.state === "paired") {
    const who = found.person.display ? `${found.person.display} ${found.person.name}` : found.person.name;
    text("pair-state", `Paired. This browser posts as ${who} until ${dateText(found.expires)}.`);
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
    const found = await ask(box, hex);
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

function text(id, words) {
  document.getElementById(id).textContent = words;
}

function say(words) {
  text("pair-problem", words);
  document.getElementById("pair-problem").hidden = false;
}

function dateText(time) {
  return new Date(time).toLocaleDateString();
}

async function publicHex(pair) {
  const raw = new Uint8Array(await crypto.subtle.exportKey("raw", pair.publicKey));
  return Array.from(raw, (b) => b.toString(16).padStart(2, "0")).join("");
}

// Keys live in IndexedDB, one for each journal.
function openKeys() {
  return new Promise((done, failed) => {
    const asked = indexedDB.open("journal-keys", 1);
    asked.onupgradeneeded = () => asked.result.createObjectStore("keys");
    asked.onsuccess = () => done(asked.result);
    asked.onerror = () => failed(asked.error);
  });
}

async function withKeys(mode, work) {
  const db = await openKeys();
  return new Promise((done, failed) => {
    const asked = work(db.transaction("keys", mode).objectStore("keys"));
    asked.onsuccess = () => done(asked.result);
    asked.onerror = () => failed(asked.error);
  });
}

function loadKey(journal) {
  return withKeys("readonly", (keys) => keys.get(journal));
}

async function makeKey(journal) {
  const pair = await crypto.subtle.generateKey({ name: "Ed25519" }, false, ["sign", "verify"]);
  await withKeys("readwrite", (keys) => keys.put(pair, journal));
  return pair;
}

function forgetKey(journal) {
  return withKeys("readwrite", (keys) => keys.delete(journal));
}

document.getElementById("pair-copy")?.addEventListener("click", () => {
  const code = document.getElementById("pair-code");
  code.select();
  navigator.clipboard?.writeText(code.value);
});

document.getElementById("pair-again")?.addEventListener("click", async () => {
  await forgetKey(box.dataset.journal);
  location.reload();
});
