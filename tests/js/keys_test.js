// Checks crates/web/src/js/keys.js against the shared test vectors, so the
// browser makes the same words and keys as the app. Run from the repo root:
//   gjs -m tests/js/keys_test.js
// Ed25519 (importRoot, inviteKey, signInvite) needs a browser; it is checked
// in Firefox by hand against derive.txt and invite.txt.

import GLib from "gi://GLib";
import { seedToWords, wordsToSeed, nextRootHash, rootSecret, toHex } from "../../crates/web/src/js/keys.js";

const decoder = new TextDecoder();
let failed = 0;

function read(path) {
  const [, bytes] = GLib.file_get_contents(path);
  return decoder.decode(bytes);
}

function check(name, got, want) {
  if (got === want) return;
  failed += 1;
  print(`FAIL ${name}\n  got  ${got}\n  want ${want}`);
}

function fromHex(hex) {
  return Uint8Array.from(hex.match(/../g), (pair) => parseInt(pair, 16));
}

for (const line of read("tests/vectors/seed_words.txt").split("\n")) {
  if (!line || line.startsWith("#")) continue;
  const [seed, words] = line.split(" | ");
  check(`words of ${seed}`, seedToWords(fromHex(seed)), words);
  check(`seed of ${words}`, toHex(wordsToSeed(words)), seed);
}
check("one wrong word", wordsToSeed(`zoo ${"abandon ".repeat(22)}art`), null);
check("23 words", wordsToSeed("abandon ".repeat(23)), null);

const vectors = {};
for (const line of read("tests/vectors/derive.txt").split("\n")) {
  if (!line || line.startsWith("#")) continue;
  const [name, value] = line.split(" = ");
  vectors[name] = value;
}
for (const name of Object.keys(vectors).filter((n) => n.endsWith(".pub"))) {
  const key = name.slice(0, -4);
  check(`${key} next_root_hash`, nextRootHash(fromHex(vectors[name])), vectors[`${key}.next_root_hash`]);
}
// The secret itself is checked through its public key in the browser.
check("root secret length", rootSecret(fromHex(vectors.seed), 0, 0).length, 32);

print(failed === 0 ? "all keys tests pass" : `${failed} failed`);
if (failed > 0) imports.system.exit(1);
