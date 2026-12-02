// A seed's 24 words and its root keys, made exactly as the app makes them
// (SPEC §4.1), so the same words work in both.

import { blake3 } from "./noble/blake3.js";
import { sha256 } from "./noble/sha2.js";
import { WORDS } from "./words.js";

const SEED_LEN = 32;
const ROOT_KEY_CONTEXT = new TextEncoder().encode("jrnl root key v1");
const NEXT_ROOT_LABEL = new TextEncoder().encode("jrnl next root v1");
const INVITE_KEY_CONTEXT = new TextEncoder().encode("jrnl invite key v1");
const INVITE_LABEL = new TextEncoder().encode("jrnl invite v1");
const BLAKE3_TAG = 0x01;

// A new random seed.
export function newSeed() {
  return crypto.getRandomValues(new Uint8Array(SEED_LEN));
}

// The 24 words: the seed's 256 bits, then 8 bits of its SHA-256, in
// 11-bit pieces (BIP39).
export function seedToWords(seed) {
  const bytes = new Uint8Array(SEED_LEN + 1);
  bytes.set(seed);
  bytes[SEED_LEN] = sha256(seed)[0];
  const words = [];
  for (let n = 0; n < 24; n++) words.push(WORDS[elevenBits(bytes, n * 11)]);
  return words.join(" ");
}

// The seed back from its 24 words, or null if they aren't a seed.
export function wordsToSeed(text) {
  const words = text.toLowerCase().split(/\s+/).filter(Boolean);
  if (words.length !== 24) return null;
  const bytes = new Uint8Array(SEED_LEN + 1);
  for (let n = 0; n < 24; n++) {
    const index = WORDS.indexOf(words[n]);
    if (index < 0) return null;
    putElevenBits(bytes, n * 11, index);
  }
  const seed = bytes.slice(0, SEED_LEN);
  if (sha256(seed)[0] !== bytes[SEED_LEN]) return null;
  return seed;
}

// Root key `root` of identity `identity`: the 32 secret bytes.
export function rootSecret(seed, identity, root) {
  const input = new Uint8Array(SEED_LEN + 8);
  input.set(seed);
  const view = new DataView(input.buffer);
  view.setUint32(SEED_LEN, identity);
  view.setUint32(SEED_LEN + 4, root);
  const secret = blake3(input, { context: ROOT_KEY_CONTEXT });
  input.fill(0);
  return secret;
}

// The pre-rotation commitment to a root public key, as an ID in hex.
export function nextRootHash(publicKey) {
  const message = new Uint8Array(NEXT_ROOT_LABEL.length + 1 + publicKey.length);
  message.set(NEXT_ROOT_LABEL);
  message.set(publicKey, NEXT_ROOT_LABEL.length + 1);
  return toHex(Uint8Array.of(BLAKE3_TAG, ...blake3(message)));
}

// A key the page can sign with but never read out, and its public key:
// a root key, or an invite key. Ed25519 keys come in as PKCS #8: a fixed header, then the secret.
export async function importRoot(secret) {
  const header = [0x30, 0x2e, 0x02, 0x01, 0x00, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x04, 0x22, 0x04, 0x20];
  const pkcs8 = Uint8Array.of(...header, ...secret);
  // The public key can only be read from a key that can be read, so read
  // it once, then keep a copy that can't be.
  const open = await crypto.subtle.importKey("pkcs8", pkcs8, { name: "Ed25519" }, true, ["sign"]);
  const jwk = await crypto.subtle.exportKey("jwk", open);
  const privateKey = await crypto.subtle.importKey("pkcs8", pkcs8, { name: "Ed25519" }, false, ["sign"]);
  pkcs8.fill(0);
  return { privateKey, publicKey: fromBase64Url(jwk.x) };
}

// An invite's random secret. Only its key's public half goes to the site.
export function newInviteSecret() {
  return crypto.getRandomValues(new Uint8Array(32));
}

// The invite key from its secret (SPEC §6.6): a key the page can sign with,
// and its public half.
export async function inviteKey(secret) {
  const bytes = blake3(secret, { context: INVITE_KEY_CONTEXT });
  try {
    return await importRoot(bytes);
  } finally {
    bytes.fill(0);
  }
}

// `invite_sig`: the invite key signs its label, a zero byte, the journal
// ID, then the joining identity's ID. Both IDs come in hex.
export async function signInvite(key, journalHex, identityHex) {
  const journal = fromHex(journalHex);
  const identity = fromHex(identityHex);
  const message = new Uint8Array(INVITE_LABEL.length + 1 + journal.length + identity.length);
  message.set(INVITE_LABEL);
  message.set(journal, INVITE_LABEL.length + 1);
  message.set(identity, INVITE_LABEL.length + 1 + journal.length);
  const signature = await crypto.subtle.sign({ name: "Ed25519" }, key.privateKey, message);
  return toHex(new Uint8Array(signature));
}

export function fromHex(hex) {
  return Uint8Array.from(hex.match(/../g) || [], (pair) => parseInt(pair, 16));
}

export function toHex(bytes) {
  return Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");
}

function elevenBits(bytes, start) {
  let value = 0;
  for (let bit = start; bit < start + 11; bit++) {
    value = (value << 1) | ((bytes[bit >> 3] >> (7 - (bit & 7))) & 1);
  }
  return value;
}

function putElevenBits(bytes, start, value) {
  for (let n = 0; n < 11; n++) {
    const bit = start + n;
    if ((value >> (10 - n)) & 1) bytes[bit >> 3] |= 1 << (7 - (bit & 7));
  }
}

function fromBase64Url(text) {
  const plain = atob(text.replace(/-/g, "+").replace(/_/g, "/"));
  return Uint8Array.from(plain, (c) => c.charCodeAt(0));
}
