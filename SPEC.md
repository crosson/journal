# Distributed Journal Forum — Design Spec

> Status: **protocol level 2 image display is implemented**. Readers may opt in to automatic display when opening posts. Remaining details are listed under [Open questions](#16-open-questions).
> Purpose of this file: a single source of truth that can be handed to Claude Code (or a human) to start implementation.

---

## 1. Vision

A forum system with **no central host**. Each forum ("journal") is a replicated, append-only set of signed entries that lives as a file on every participant's machine and syncs peer-to-peer. Think hobbyist phpBB forum, but nobody owns the server and nobody owns the name.

**Example:** "RC Hobbyist Forum" — someone creates the journal, advertises it, people join, and every member carries a copy.

### Design principles
- **No hosting required.** Every participant runs a local instance. Optional always-on peers (gateways, a Raspberry Pi) improve availability but have no authority.
- **No one owns a name.** Journals are identified by a unique ID derived from their genesis entry. Anyone can start a competing "networking" or "seattle" journal; people choose which to join.
- **Small by design.** Communities fracture into focused journals; large journals **archive and continue** with a window of recent history.
- **No algorithms.** All sorting is plain, user-chosen, and explainable. No hidden ranking, no personalization.
- **No downvotes.** Stars only, on posts only.
- **Communities moderate themselves.** The protocol makes moderation *visible* (public signed log, required reasons) and *escapable* (cheap forks), but does not dictate how much moderation a community wants.
- **Offline-first.** Write while offline; entries sync when connectivity returns — over the internet, LAN, or even a USB stick.
- **Simplicity on the protocol side.** When in doubt, leave it to communities (e.g., no protocol-level "mark as solution").

---

## 2. Architecture overview

```
 Clients ──► Shared core (Rust library) ──► Storage (per journal)
                 │                          ├─ Journal file  (canonical truth)
                 ▼                          └─ SQLite index  (disposable cache)
              Network (iroh, DHT, journal links)
```

| Component | Choice | Notes |
|---|---|---|
| Core library | Rust | Single implementation of validity rules, shared by all clients |
| Canonical storage | Append-only journal file of signed entries (envelopes) + body store | The thing that is synced, archived, forked, copied to USB |
| Index / views | SQLite (WAL mode) | Derived: threads, stars, mod state, FTS5 search. Can be deleted and rebuilt from the journal at any time. Never the source of truth. |
| Alt. index (optional) | redb + tantivy | All-Rust option if we want to avoid C/SQL entirely; journal-as-truth makes swapping cheap |
| Encoding | Canonical CBOR | Deterministic bytes for signing |
| Hashing | BLAKE3 | Entry ID = hash of canonical bytes |
| Signatures | Ed25519 | Versioned to allow future post-quantum (e.g., ML-DSA) |
| Networking | iroh (1.0, stable June 2026) | Dial peers by public key; QUIC; NAT hole punching; relay fallback; local-network discovery |
| Set reconciliation | Negentropy (range-based) | Efficient "what do you have that I don't" |
| Peer discovery | DHT lookup by journal ID + peers listed in journal links | |
| Future option | Willow protocol | Has native deletion/pruning; not mature yet — keep data model compatible-ish |

### Security posture of storage
- SQLite is an embedded library: **no network listener, no port**.
- Peers never exchange database files or SQL — only signed entries, validated by the core before insert.
- **All queries are parameterized.** User content is always data, never SQL. (We do *not* filter "SQL-looking" text — code blocks with `DROP TABLE` are legitimate content.)

---

## 3. Clients

Both clients wrap the same core library.

### Local app
- Tauri desktop first, mobile later.
- Talks only to the local daemon. The daemon owns the journal files, the index, and the network; the app never touches them itself.
- Syncs newest-first, backfills older entries (gaps shown as "loading older…").
- Outbox for offline posts ("3 posts waiting to sync").

### Command-line tool (testing only)
- For testers and scripts. Keeps its data in `~/.journal` (or `--home DIR`).
- Keeps the seed **unencrypted** in `~/.journal/seed` (readable only by you), unlike §4.1. Not for real use.
- Never copy a whole `~/.journal` to another machine: the device keys would be on two machines, and their entries would clash (§9.2). Share journals with `export` and `import`.

### Web gateway
- A peer that also serves HTML for people who just want a webpage.
- Reading needs no key. Posting uses a **device key held in the browser** (see §4.4).
- Doubles as an always-on seed. Anyone can run one; no gateway is authoritative.
- Must sanitize rendering (see §8) and send a strict Content-Security-Policy.
- **Links:** pages work with no scripts, so there is no "open this?" question. Instead each link's real domain shows after it, in punycode: *my photos (example.com)*. A link with no domain to show is plain text.
- **Names:** a web reader has no petnames, so a display name always shows with the `~name` and sigil.
- **Hidden words** are one click away (§9.5), on a page that asks search engines not to list it. **Held words** (waiting for a mod, §6.4) are not shown on the web at all, so a stranger can't use an open journal to publish spam through a gateway. Members still see them in the app.

**Operator** means the person who runs a gateway. It is not a journal role: an operator has no power in a journal, and a journal's admins have none over a gateway.

**Keep it light:**
- One program and one data folder. No outside database, no other services, no build step for the pages.
- Reading works as plain HTML with no JavaScript. Scripts are small, and only for what needs them (pairing, posting).
- Pages load nothing from other sites: no outside fonts, scripts, or trackers. The only exception is inside an ad box (below).

**Keyless:**
- A gateway **follows** a public journal: it fetches and syncs it like any reader, without joining (§6.6: reading a public journal needs no membership). It is not a member, and is on no member list.
- It has no identity, no seed, and no device key, so it can't post, star, vote, invite, or moderate as anyone. There is no key for a thief to steal but its node key, which never signs entries (§4.9). It won't start in a data folder that holds a seed or device keys.
- **A private journal is never followed.** The genesis says whether a journal is private, and the genesis is checked against the journal ID. So a peer that hands over a private journal without a login is refused, before anything is saved. It is checked again each time the journal opens. Gateways for private journals come later, with a sync-only cert (§14.8).
- The operator picks journals by link. Visitors can't make a gateway follow anything. A link holding an invite secret is refused, so no secret sits on a web server.
- Everything it gets is checked like any entry from any peer. With writing off, only `GET` and `HEAD` work, and there is no form but search. There are never cookies.
- **Search** is the costliest thing a visitor can ask for, so on the web it takes a few words only, and one search runs at a time. Others are asked to try again.
- **Floods:** it caps open connections, in all and from each address (an IPv6 /64 counts as one). Each connection carries one request, of about 32 KB at most (192 KB with writing on). A visitor gets 10 seconds to ask and be answered, then 60 to read the answer. Reads wait in a short line, so many visitors can't pile up work. Nothing about a visitor is kept once their connection ends, but a count for the writing caps (below). A proxy or CDN in front can filter traffic, but must not store pages (§9.6).
- **Writing** (off by default) has three settings: `off`, `paired` (people who pair a browser with their app), and `anyone` (newcomers may also sign up).
  - It needs HTTPS and a site of its own, not a path: a browser shares its keys with every page of the same site. So it can't be on when `path` is set.
  - The operator gives the site's **public address**, like `https://forum.example.com`. With writing on, the gateway won't start unless it begins with `https://` and `path` is empty. The one exception is `http://localhost` or `http://127.0.0.1`, to try writing on your own computer: browsers count it as secure. `Origin` is checked against it.
  - Pages that need it load one script file of ours: `script-src 'self'; connect-src 'self'`, and no inline scripts. Every other page keeps no scripts at all. Reading still works without scripts.
  - Only signed JSON is taken, from the site's own pages (`Origin` is checked). Every entry is validated like one from any peer, and must be signed by a `web` key. Log entries must be signed by that identity's root and belong to someone in, or just joining, a shown journal.
  - Requests may be bigger than when reading, up to the biggest entry the journal allows. There are caps, for each address and in all, on entries prepared and handed in each hour.
  - **Sign-ups are capped**, for each address and in all, each hour, so a gateway can't be used to mass-produce accounts: 5 an hour from each address, and 100 for the whole site. The journal's own admission rules still apply (§6.4, §6.6).
- **Honest limit:** a dishonest gateway can leave posts out, or show wrong words on its own pages. It can't put them into the journal without a key: the app checks every signature, so anyone can compare. §4.4 says what it could do to the browsers that use it.

**Fits many hosts** (a home box, a small VPS, a container, behind another web server):
- It speaks plain HTTP on one port. The host or a reverse proxy in front does TLS. Posting needs HTTPS, because browsers only give WebCrypto to secure pages.
- It works at the root of a site or under a path (`example.com/forum/`).
- Settings come from one small file, and environment variables can override them: site name, address and port to listen on, public address, path, data folder, links of the journals to show, writing, caps.
- **Nothing is shown until listed.** The operator lists each journal to show. A private journal is never shown to someone not signed in (§6.7), even if listed.
- It needs a process that stays running, a disk that is kept, and outgoing UDP. No open UDP port is needed (§14.2). Hosts that only serve files, or that stop the program between requests, can't run it.
- **Its own look:** operators can set a site name and add a CSS file, a header, and a footer. The header and footer are HTML with no scripts; the strict CSP still holds.

**Ads** (optional, off by default):
- Ads belong to the gateway, never to a journal. No entry can carry, ask for, or block one.
- There are three fixed slots: top, side, and bottom. To turn one on, the operator puts the ad network's HTML in a file for that slot. No code changes.
- **Ads run in a locked box.** Each slot is a sandboxed iframe with its own origin, so an ad's scripts can't see the page, the browser's key, or the posts, and can't post as anyone. This matters because a non-extractable key can still be *used* by any script on its page. The box never gets same-origin with the gateway, and can't move the reader to another page. The ad file also gets the sandbox as a response header, so opening it directly is just as locked.
- The main page keeps its strict CSP. Only the ad box has a looser one.
- **Clicking an ad opens an ordinary new tab.** Our pages cut the link between the two tabs (`Cross-Origin-Opener-Policy`), so the new tab can't move the reader's page. Browsers only obey this over HTTPS, so a gateway with ads should use it.
- The box is told nothing about the reader or the page (no referrer, no thread name, no identity).
- Ads are labeled "Ad". They are never placed among posts or comments, and never change the order of anything.
- No ads on sign-up, pairing, or seed-word pages, or on any page of a private journal.
- **Honest limit:** some ad networks don't allow being in a box. Those won't work here. And an operator can always change their own copy of the code, so these rules bind our program, not a dishonest gateway (§4.4).

---

## 4. Identity

### 4.1 Keys
- **Root key** per user. Signs certificates only — **never posts**.
  - Stored encrypted at rest; unlocked only to issue/renew/revoke.
  - Derived from a **24-word seed phrase** (BIP39-style) for paper backup.
  - **The seed derives the whole root chain** (root 1, root 2, …): each root's pre-rotation commitment is the hash of the next. One paper backup covers both everyday recovery and compromise rotation.
  - **Exact derivation (v1):**
    - Seed phrase = BIP39 English, exactly 24 words, encoding a 32-byte seed (the BIP39 passphrase step is not used).
    - Root key number `r` of identity number `i` (both count from 0; root 0 is the inception key) = Ed25519 secret key `BLAKE3-derive_key("jrnl root key v1", seed ‖ i as u32 big-endian ‖ r as u32 big-endian)`.
    - `next_root_hash` = Id of `BLAKE3("jrnl next root v1" ‖ 0x00 ‖ next root public key)`, stored like any Id (tag + digest).
- **Device subkeys** do all day-to-day signing (desktop app included).
  - Device keys are **random, not derived from the seed**. A lost device key is revoked and replaced, so it needs no backup, and a leaked seed doesn't reveal device keys.

### 4.2 Identity ID
- Identity ID = **hash of the user's inception entry**, not the root public key.
- Root can rotate without changing identity; reputation, invite-tree position, and sigil persist.

### 4.3 Identity log
A small per-user append-only log containing: inception, device certs, revocations, rotations, profile updates. Journals reference identity IDs; peers pull identity logs alongside posts to verify cert chains.

- **One line, not one chain per signer.** Only the owner writes this log, with a root key. So each entry's `seq` is one more than the entry before it, and `prev` points to that entry, whichever root key signed it. Every entry has exactly one place in the line.
- **Slot conflicts** (two entries with the same `seq`):
  - A valid `id.rotate` beats any entry signed by the old root at the same `seq`. The losing entry and everything after it on its branch are void. This defeats a thief who has the old root key but not the seed. An `id.retire` signed by the pre-committed next key wins the same way.
  - Two valid rotations at the same `seq` → the identity is frozen and flagged as disputed (§4.6). Only someone holding the seed can make them.
  - Two other entries signed by the same root at the same `seq` → proof that root key was copied; the identity is flagged. Neither entry, nor anything after them, takes effect. The owner recovers by rotating at that same `seq`, which beats both.

### 4.4 Device certificates
Fields: subkey, kind, label, allowed journals, allowed actions, expiry, cert ID.

Actions are exactly `post`, `comment`, `star`, `edit`, `delete`, `invite`, `moderate`, and **`sync`** (hold and serve data only — used for seeds, §14.8). An unknown action name makes the cert invalid; new actions come with a new type version (`tv`).

**Kind** is a fact from a fixed list. It says what sort of key this is, and the rules check it:

| Kind | For | Limits | Default expiry |
|---|---|---|---|
| `app` | desktop or phone app holding its own key | none | 1 year, auto-renew |
| `web` | key held in a browser (below) | may not have `moderate` | 30 days |
| `seed` | always-on box that holds and serves data | may only have `sync` | owner's choice |

**Label** is free text the user picks ("my laptop", "work phone"), ≤64 chars, for display only. No rule depends on it. Default is generic ("device 1") for privacy (§4.9).

- **Moderation powers are never delegable to a web key** (enforced by `kind`).
- **Journals are run from the app.** Founding a journal (`journal.genesis`) and every admin or mod entry (knobs, topics, roles, `mod.*`, `member.revoke`) need the `moderate` action, which web keys can't have. Web admin tools may come later; not in v1.
- **Which action each journal entry needs** (the signer's cert must allow it in this journal, §9.2 step 2):

  | Action | Entries |
  |---|---|
  | `post` | `post.create`, `member.admit` (a key that can't post has no reason to join) |
  | `comment` | `comment.create` |
  | `star` | `star.set` |
  | `edit` | `content.edit` |
  | `delete` | `content.delete` |
  | `invite` | `invite.create`, `invite.revoke` of your own invite |
  | `moderate` | `journal.genesis`, `journal.knobs`, `topic.*`, `role.*` (except stepping down), `mod.*`, `member.revoke`, `invite.revoke` of someone else's invite |
  | any one action | `member.leave`, stepping down — anyone must always be able to give power away |
  | `sync` | no entry: it only lets a seed box log in to fetch and serve a private journal (§14.7) |
- Clients show device labels ("posted from web").

**Pairing a browser** (you have the app):
1. On the journal's page, the browser makes a non-extractable Ed25519 key with WebCrypto and shows a **pair code**: the journal, the public key, and the site's name. Each journal gets its own key, so pairing never links two of your identities. The browser keeps the key in its own storage (IndexedDB).
   - **The gateway draws the key's sigil and name**, from the same code as the app, so the two always match. The script sends it the public key, which is no secret. (The gateway serves the script anyway, so this asks for no new trust.)
   - **Seeing the yes:** while the page is open, the script asks the gateway every 5 seconds, for up to 15 minutes, whether the key has a live cert in this journal. It's a read-only question about public data, under the same caps as any visit. On later visits the page asks once, and says who the browser posts as and until when, or that it ran out.
2. You paste the code into the app. It shows the journal, the site's name **as the code claims it**, and the key's sigil, which the browser shows too. If they match and you say yes, the app signs a `web` cert: this journal only, no `moderate`, 30 days. Its label is generic ("web 1"); the app remembers the site's name on its own disk.
3. The cert reaches the gateway by normal sync, and the app syncs right away. The gateway and the app never talk to each other directly.
4. The app lists paired browsers. "Turn off" revokes one (§4.5). After 30 days, pair again.

Only paste a code you just made yourself: a yes lets that key post as you. The paste screen says so.

**The pair code** is one line:
```
jrnl-pair:<journal-id>?key=<public-key>&site=<site-name>
```
- The journal ID (33 bytes) and the key (32 bytes) are lowercase hex. The site name is percent-encoded UTF-8: 1–64 characters, no control characters.
- Each field appears once; anything else makes the code bad.
- The key's sigil follows §4.7, using the BLAKE3 hash of the key as `d`.
- The code holds no secret: the private key never leaves the browser. Pasting it in the wrong place only shows the journal and the key.
- `jrnl-pair:` is never registered as a link type, so no page can pair by a click. You paste it into the app yourself.
- The app refuses a code for a journal you're not in, or a key that is already one of your devices.

**Web invite links:**
- A member writing from the web makes one on the journal's **invite page**, as in the app: how many uses, then the link and *Copy*. The browser makes the secret and sends only the invite key's public half, so the site never sees the secret.
- The **join page** (`/j/<journal>/join#invite=…&entry=…`) reads the secret from the part after `#`, which browsers don't send. It offers: *Join as* you, if this browser signed up on the site already; *Sign up here*; or the matching `jrnl:` link with *Copy*, to paste into the app. The browser signs `invite_sig` itself (§6.6).

**Starting on the web** (no app yet):
1. **The browser** makes the seed and shows the 24 words, with *I've saved them* and *Copy*, as the app does. It doesn't test you on them, and asks no name. The words are never sent or stored, so unlike the app it can't show them again; the page says so. Identity 0, root key 0 is used. Without an invite, you can sign up only to a journal anyone may join.
2. **The browser keeps root key 0**, non-extractable, beside its device key. **The gateway never holds anyone's key.** The root signs the inception, the profile, and a `web` cert (all journals, no `moderate`, 30 days). The browser renews that cert when you visit a page that writes, once 15 days or fewer are left (or it ran out), so the log grows by about two entries a month at most. This is the one case where a root key is not encrypted with a passphrase (§4.1).
3. Signing up is also joining a journal, so a gateway keeps no identity that isn't in one. Other journals on the same site then use the same identity; the page says so (§4.9).
4. **Moving to the app:** you type the 24 words and the journal's link. The app fetches your log first, and stops if it can't. It rotates to the next root (§4.6), so the browser's root is dead. **Certs outlive a rotation**, so it then lists every device and revokes each one you don't keep; all are revoked unless you say otherwise. You are the same person; the browser can be paired. An app that already has a seed needs a new data folder for this.
   - **In the app:** its first screen offers *Make a new identity* or *Import from a web client* (and, smaller, restoring the app's own 24 words). Import asks for the words and the journal's link, then a passphrase as usual. The app follows the journal (§3), finds the identity whose inception root is root key 0 of identity 0, and stops if there is none. It rotates, gives itself an app cert, and lists the other devices, each with a *Keep* box left empty; it turns off the rest with one cut (§4.5). A kept browser still writes until its cert runs out, but can't renew it; pairing it from the app keeps it going.
5. **Lost browser data:** type the words on the web. It does the same as step 4, in the browser. *Not built; we might do it later (TODO.md).*

**Signing in the browser:**
- The gateway prepares each entry and the browser signs its ID. Nobody signs in and there are no sessions: anyone may ask for an entry to be prepared, and it is worth nothing without the key.
- The browser remembers its last entry in each journal, and its log's last entry. It won't sign one that doesn't come right after. So a gateway restored from an old backup can't make an honest user sign two entries with one `seq` (§9.2, §4.3).
- **How a post goes:**
  1. You write on the journal's **write page** (`/j/<journal>/write?topic=…` or `?post=…`). It runs the script and has no ads. Reading pages keep no scripts.
     - **Star, edit, delete** work like the app's. Under a post: *☆ Star*, *Comment*, and *…*; under a comment: *…*. Reading pages can't tell who is looking, so these are plain links to the write page (`?star=…`, `?unstar=…`, or `?entry=…`). There the script asks the gateway who the browser posts as. *Star* stars the post, unless it is starred already, and goes straight back; the post then shows *★ Starred* and *Unstar* (`?starred=1`), for that visit only. *Unstar* takes the star off and goes straight back. *…* shows *Star* or *Unstar* (posts only), then *Edit* and *Delete* if the entry is yours, then *Close*. Delete asks "Delete this for good?" with *Delete* and *Keep*. Edit shows the words in a box, with *Save* and *Cancel*.
     - **Mentions in an edit:** each `@[n]` shows in the box as `@~name`. On save, the gateway turns each `@~name` of someone the entry already mentions back into a mention. You can take a mention out, but not add a new one from the web yet.
  2. The browser sends the words, its public key, and the ID of its last entry. The gateway checks the key has a live `web` cert here, builds the entry, and sends back the entry, its body, its ID, `seq`, and `prev`.
  3. If the gateway's chain for that key doesn't end at the browser's last entry, it says so and prepares nothing: "this site is behind" if it lacks that entry.
  4. The browser checks `seq` and `prev` come right after its last entry. It signs `"jrnl entry v1\0"` plus the ID (§13.1), and nothing else. It saves the signed entry as **sent**, then hands it in.
  5. The gateway checks it like any entry from any peer. Only `post.create`, `comment.create`, `star.set`, `content.edit`, and `content.delete` for now, signed by a `web` key. It answers: in, held for a moderator, refused, or "this site is behind".
  6. In: the sent entry becomes the last one. Refused: the browser drops it, like the app does with a refused entry of its own. No answer, or behind: it keeps it, and hands it in again first next time.
  7. The gateway syncs with its peers right away, so the app sees the post soon.
- Write requests are JSON, from the site's own pages (`Origin` must be the public address), and may be up to about 192 KB. Each address may prepare 120 entries an hour and hand in 30. The whole site: 2,000 and 500. For these caps the gateway counts requests per address (an IPv6 /64 counts as one) for an hour, and then forgets them. It keeps at most so many addresses; when full, newcomers are told it is busy. Like the connection caps, this computer is not counted, since a proxy here speaks for many.
- **Honest limit:** the gateway serves the page's code. A dishonest one could use a browser's keys while its page is open, or steal the words at sign-up. Moving to the app stops someone who has the keys, not someone who has the words. Only starting in the app avoids trusting a gateway; the sign-up page says so. A paired browser risks least: one journal, no moderating, 30 days.

**Passkeys: skipped** for now (signature format awkwardness + current scrutiny).

### 4.5 Revocation
- Revocation entries specify a **causal cut**: the last legitimate entry hashes from that key. Anything else signed by that key is void.
- **One revoke covers every journal.** `id.device_revoke` lives in the owner's identity log, which every journal that identity is in reads; no journal admin is involved. Its cut lists the device's last good entry in **every** journal it wrote in. In a journal the cut lists nothing for, all of that device's entries are void, so a thief's posts there can't survive.
- **"I lost this device"** in the client writes a revoke into **each** of the user's identity logs that certified the device (one per journal under the default of a new identity per journal), in one step. *Not built; we might do it later (TODO.md).*

### 4.6 Loss vs. compromise
**No social recovery** (rejected as ripe for abuse). The design goal: a *lost* key is an inconvenience; a key *used by an attacker* is the threat.

**Lost keys (no seed phrase either):** make a new identity, pass probation, start over; optionally post links to your old posts. Old content stays **safe and immutable** — no one holds its keys. Mods who know you may fast-track the new identity (approve posts, re-grant roles) — community judgment, not protocol.

**Keys used by an attacker:**
| Stolen | Defense |
|---|---|
| Device key | Revoke it from your root (causal cut) |
| Root key | **Pre-rotation** (KERI-style): rotate to the pre-committed next key derived from your seed; the thief's root is dead |
| Seed phrase | No cryptographic fix (it's the master). **Community backstop:** mods `member.revoke` the hijacked identity in their journals; you rejoin with a new identity |

- **`id.retire`** — kill switch signed **only by the owner** (root or pre-committed next key); everything signed afterward is invalid everywhere. For walking away cleanly from a suspected compromise.
  - **Mods cannot retire identities** (that would give one journal's mod global power). The mod-level equivalent is `member.revoke`, which removes an identity from *their* journal only.
  - Owner retires globally (`id.retire`); mod removes locally (`member.revoke`).
- **Conflicting rotations** (two valid-looking rotations): identity is frozen and flagged as disputed; communities handle it via `member.revoke` and re-admission.
  - While an identity is disputed, or flagged for a copied root (§4.3), devices certified **before** the problem slot keep working; certs after it don't count.

### 4.7 Profile, sigils, names
- Display names are not unique and not trusted. Per-journal display names allowed.
- No avatars (no media). Instead every identity gets:
  - **Sigil:** mirrored 5×5 grid + color(s), derived from the identity ID hash.
  - **Proquint name:** pronounceable two-word name from hash bits, e.g. `~lusab-dorif`.
  - **Short fingerprint** (hex).
- Sigils/names are for **recognition, not verification** (grid 15 bits + color 4 bits = 19-bit sigil; with the 32-bit name, 51 bits — grindable).
  - Clients keep a local record of known identities and **warn on lookalikes**.
  - Full fingerprint shown when trust matters (accepting invites, mod certs).
- The same rules apply to journal IDs (§5.4).

**Exact rules (v1).** All come from `d`, the 32-byte digest of the ID (the ID without its 1-byte hash tag). Bytes are `d[0]`…`d[31]`.

- **Proquint name** — from `d[0..4]`: two 16-bit big-endian words, each written as one proquint word, joined by `-`. A word `w` is five letters: consonant `(w >> 12) & 15`, vowel `(w >> 10) & 3`, consonant `(w >> 6) & 15`, vowel `(w >> 4) & 3`, consonant `w & 15`. Consonants: `b d f g h j k l m n p r s t v z` (0–15). Vowels: `a i o u` (0–3). Example: `lusab-dorif`. Clients show identities as `~lusab-dorif`.
- **Grid** — from `d[4..6]` as a 16-bit big-endian number `g`. Only the left 3 columns are stored; columns 3 and 4 mirror columns 1 and 0. Cell (row `r`, column `c`), for `r` in 0–4 and `c` in 0–2, is filled when bit `14 − (3r + c)` of `g` is 1 (bit 0 = lowest). The top bit of `g` is unused.
- **Color** — `d[6] >> 4` picks the fill color from this list (0–15):

  | # | Color | # | Color | # | Color | # | Color |
  |---|---|---|---|---|---|---|---|
  | 0 | `#e6194b` red | 4 | `#911eb4` purple | 8 | `#9a6324` brown | 12 | `#000000` black |
  | 1 | `#3cb44b` green | 5 | `#42d4f4` cyan | 9 | `#800000` maroon | 13 | `#a9a9a9` grey |
  | 2 | `#4363d8` blue | 6 | `#f032e6` magenta | 10 | `#808000` olive | 14 | `#bfef45` lime |
  | 3 | `#f58231` orange | 7 | `#469990` teal | 11 | `#000075` navy | 15 | `#b8860b` gold |

  Filled cells use the color; empty cells use a fixed light tile `#f5f5f5`, the same in light and dark themes, so a sigil always looks the same.
- **Short fingerprint** — `d[0..8]` as 16 lowercase hex digits in groups of 4: `1ba9-c263-09fd-6586`.
- **Full fingerprint** — all of `d` as 64 lowercase hex digits in groups of 4.

### 4.8 Misc
- Multiple identities per person are allowed; the invite tree, not identity, bounds abuse.
- All keys and signatures carry a version field (algorithm agility).

### 4.9 Anonymity
- **Pseudonymous by default.** An identity is just a keypair. No email, phone, or real name is ever required. Founders can be anonymous too.
- **Many unlinkable identities from one seed:** separate identities come from separate derivation branches of the same seed. They can't be linked unless the seed leaks; still one paper backup.
- **New identity per journal by default.** Joining or founding a journal makes a fresh identity from the next seed branch, so your journals can't be linked. **Carrying an existing identity** (one name and reputation across journals) is a one-click option.
- **Device cert scope defaults to `*`** (not a list of journals), so the public identity log doesn't reveal which journals you use.
- **Generic device labels** by default ("device 1", not a machine name).
- **Optional timestamp rounding** (to the hour) to hide time zone and routine. Safe because timestamps are display-only.
- Invites inherently link inviter and invitee (that's how the invite tree works); anonymous users should know this.
- **IP address masking is the user's job** (VPN, Tor, etc., at their own level). The app does not try to hide IPs.
- **One node key per client.** The node key is the machine's network address (§14.1), never part of an entry, so identities stay separate in everything stored and shown. But someone who shares two of your journals, or a relay, can see that the same machine syncs both. (Later: an opt-in node key of its own for one journal.)
- Client disclaimer: *"This hides who you are from other members. It does not make you untraceable."*

---

## 5. Journal structure

```
Journal  (e.g., "RC Hobbyist Forum")
└─ Topic       (category; created by admins)
   └─ Post     (created by members)
      └─ Comment  (flat, chronological; no threading)
```

Example:
```
RC Hobbyist Forum
├─ Admin               (posting restricted to mods)
│  ├─ 📌🔒 Rules
│  └─ 📌 Weekly Challenge
├─ General
│  ├─ General Discussion
│  └─ Request for Help
└─ Quad Talk
   └─ General FPV
```

- **Comments are flat.** Context is preserved with **quote-reply**: a comment references another comment, or the post it is on, **by hash only**; the client fetches the quoted text when rendering. If the original is deleted, the quote shows "[deleted]". (Text manually pasted into a comment is that author's content.)
- **Per-topic posting rights** (e.g., "only mods can create posts here").
- **Edits:** authors may edit their own posts/comments. An edit is a new signed entry pointing to the original; the original is kept. Clients show **"edited"** with full history one click away.

### 5.1 Stars
- **Posts only**, one star per identity per post; star/unstar toggles (latest wins, using the same tiebreak as settings, §9.4). Starring your own post is allowed. The count is the number of identities whose latest star on the post is on.
- **No downvotes. No stars on comments.**
- Stars from **probation** identities are valid but do not count until graduation. Stars from people who were later removed keep counting.

### 5.2 Sorting (no algorithms)
User-chosen, always labeled in the UI:
- **Latest activity** (default; bumped by comments)
- Newest post
- Most stars — posts made this week / this month / all time, ranked by all their stars
- Most comments

Pinned posts always appear above the sorted list. Sorting uses the display clamp on times (§11), so a future time gets no boost.

### 5.3 Archive and continue
When a journal grows large (see `archive_warn_bytes`), an admin can **archive and continue** (details in §7.2): a successor journal carries the community plus a chosen window of recent history; the original is frozen and redirects. New members download only the successor.

---

### 5.4 Discovery and naming

**No directories, no discovery features.** A journal link (§6.6) is the whole invitation. Communities advertise however suits them — a Reddit post, a blog, a flyer QR code, or a post in another journal linking to like-minded groups. Zero cost of entry; nothing to build.

**The only built-in "directory" is lineage**, derived automatically from genesis and archive entries:
- *"This journal was archived — continues in X"* (successor)
- *"Forked from Y"* (§7.4). Lineage only looks back: a journal never lists its forks.

**Three name layers** (Zooko's triangle):

| Layer | Example | Unique? | Trusted? | Set by |
|---|---|---|---|---|
| **ID → sigil + proquint** | hash of genesis / inception | Globally | Yes | Math |
| **Nickname** | "Seattle Forum", "Dave" | No — collisions are fine (e.g., forks keep the name) | No — anyone can claim it | Journal admins / the identity itself |
| **Petname** | "Seattle (the good one)", "Dave from the track" | **Locally** (per user) | Yes | The user |

Display rules:
1. Show the petname if set — it's the only name you can fully trust.
2. Otherwise show the nickname **always next to the sigil**, styled as a self-claim.
3. Never show a nickname without a sigil.

**Automatic petnames:** the client assigns one at first trust (joining a journal, accepting an invite, first reply to someone), defaulting to the nickname at that moment. A later impostor lacks your petname and shows with a different sigil.
- **Local uniqueness:** if two joined journals (or known identities) would share a petname, the client prompts to differentiate, suggesting "Seattle (2)".

**Lookalike warnings:** new nicknames/sigils are compared against petnamed items — Unicode confusables, near-identical spellings, sigils differing by a cell or two → *"This looks like **Seattle (the good one)** but it's a different journal."*

**Storage:** petnames (like personal mutes) are local-only in v1, with export/import. Encrypted sync across your own devices can come later.

---

## 6. Roles, moderation, governance

### 6.1 Roles
| Role | Can |
|---|---|
| Founder / Admin | Everything a mod can, plus: appoint/remove mods, edit topics, change knobs and rules posts, **prune**. **With admin quorum (§6.9):** add/remove admins, archive the journal |
| Moderator | Pin, lock, move, hide, approve, revoke members (sweep may only hide). **Cannot prune** |
| Member | Post, comment, star, edit own content, invite (if allowed) |
| Probation | Post and comment under probation rules; stars don't count |

### 6.2 Moderation actions
All are signed entries and **require a reason code**, except approve and the undo direction (unhide, unlock, unpin), which need none:
- **Pin / unpin** (with a position, a small number; pins show in position order, lower hash first on a tie). A pin belongs to the post, so a moved post stays pinned in its new topic.
- **Lock** (no new comments; edits, stars, and hides still work) — e.g., the Rules post is pinned + locked
- **Move** post to another topic
- **Hide** post/comment — shown collapsed as *"Hidden by ~name: reason"* with a reveal toggle (default)
- **Prune** post/comment — body dropped for good (§9.5). **Admins only.**
- **Approve** a join request, a probation post or comment, or a **member** (graduates them at once — for people the mods already know)
- **Revoke** member — optionally with a **sweep** and a **branch** (below)

**Reasons:** every mod action carries a `reason_code` from a fixed list: `spam`, `off_topic`, `rules`, `other`. Clients show friendly text for each code. A mod may add an optional free-text `note` (≤500 chars). The code is a fact, kept forever in the public mod log. The note is words, stored in the mod action's body, and can be pruned like any other words (so a rogue mod can't leave abusive text that can never be removed). Clients show the note where the hidden or pruned content was.

**Any mod can undo any mod's** hide, pin, lock, or move. There are no protocol rules between mods: a hide may be temporary by plan, and admins deal with mods who squabble.

**Targets:** hide targets a post or comment (covering all its edits); a hidden post still takes comments. Prune targets a post or comment (all versions), or a mod action (to remove its note). Pin, lock, and move target posts. Nothing can be done to a deleted post.

**Mods hide, admins prune.** Mods can only hide: hidden content stays one click away for everyone, an admin can undo it, and users always see what was hidden and why. Removing words for good is an admin's call — a mod hides, and an admin decides whether it is pruned (the community status page lists hidden items for admins to review). One admin may prune alone; no quorum, so spam cleanup stays quick. A stolen admin key could prune a lot, but authors keep their pruned text and can bring it back in a fork (§9.5).

**The protocol does not judge legality.** There is no "illegal" code. Prune is a neutral tool; what a community prunes, and why, is the community's business and is always public.

**Revoke with sweep:** `member.revoke` has `sweep: none | hide | prune`. One entry hides or prunes every post and comment the revoked member (and, with `branch`, everyone in the branch) wrote in the revocation's causal past. This is how a community cleans up a spam bot in one step. A mod's sweep may only `hide`; `sweep: prune` needs an admin.

**Roles first:** `member.revoke` can't target anyone holding a role. To remove a mod or admin, first take the role away (`role.revoke`: an admin for mods, a quorum for admins), then revoke the membership. Otherwise one stolen key could knock out every other admin without a quorum.

**Branch revoke:** `member.revoke` with `branch: true` also revokes everyone admitted through the target's invites, all the way down the invite tree, with the same sweep. A branch revoke **skips role holders and everyone below them** in the tree: their trust was given separately. Trust in the inviter is gone, so trust in their invitees is gone too. Anyone wrongly removed can get a new invite and rejoin. A revoked identity can come back **only through a new invite** — never by self-admitting (open mode) or a join request (approval mode).

### 6.3 Checks on over-moderation (built into the protocol)
- Public, signed mod log with required reasons.
- Hidden content remains one click away by default.
- Cheap forking (see §7).

### 6.4 Admission & spam
- **Invite trees with accountability:** every member records who invited them; mods can revoke whole branches (§6.2) and remove invite privileges.
- **Probation for new keys:** posts and comments held for approval (or flagged) until graduation. Graduation is computed deterministically from the causal past: **N approved posts — never days** (timestamps never affect validity).
  - **Your bar is set when you join:** N is the `probation_posts` value in your `member.admit`'s causal past. Changing the knob later only affects people who join after.
  - **Graduation sticks.** The approval that brings you to N is your graduation; nothing undoes it except a revoke.
  - **What counts:** with `probation_approval` on, posts a mod approved. With it off, every post. Comments never count. Each post is judged by the `probation_approval` value in its own causal past, so turning approval on or off only affects later posts.
  - **Coming back starts over:** after a leave or revoke, only posts and approvals after your new admit count, against your new bar.
  - **Mods can graduate someone at once** with `mod.approve` on their identity — one click instead of N approvals, for people the community already knows. A journal of friends can also set `probation_posts: 0` and skip probation entirely.
- Spam/rate limits that aren't deterministic live in **relay policy**, not validity (see §9.1).

### 6.5 Genesis knobs (protocol-enforced; keep short)
Admission mode and invite quota, probation, visibility, post size, archive warning size — full list with defaults in §13.4. Plus the admin list and per-topic posting rights.

Everything else is community norms, written in the pinned Rules post.

**Fixed rules (not knobs):**
- Probation members cannot invite (protects invite-tree accountability).
- Only mods approve probation posts.
- **Knob changes apply going forward only:** each entry is judged against the knobs in its own causal past. Shrinking `post_max_bytes` doesn't invalidate old posts; tightening admission doesn't remove members.
- **Each setting stands alone.** If two admins change different knobs at the same time, both changes apply. If they change the same knob at the same time, lower hash wins (§9.4).
- **Visibility is set once, in genesis.** It never changes in place. Going public → private takes a fork or an archive successor, so the switch is deliberate and visible to everyone. Private → public is never allowed: members joined expecting privacy.
- **`protocol` only goes up, one level at a time** (§13.4).
- **New knobs are added at a protocol level.** A journal at an older level keeps the rules and knobs it started with; it does not gain a new knob from a client update. To use a later knob, admins raise `protocol` with a visible `journal.knobs` entry (§13.5).
- Journal name/description are editable by admins (names were never identity).

### 6.6 Invites & joining
**Journal link** (QR codes encode the same string):
```
jrnl:<journal-id>?peer=<node-id>&peer=<node-id>[&invite=<secret>&entry=<invite-entry-id>][&from=<parent-id>][&snapshot=<last-part-id>]
```
The journal ID (all 33 bytes), node IDs, the invite secret, and the entry IDs are written as lowercase hex. A fork's or successor's link names its parent (`from`); a successor's also names its snapshot's last part (`snapshot`, §7.3), so a joiner can fetch the snapshot: from that part back to the genesis, each part's `prev`. A wrong one just fails the join. Postable anywhere — Reddit, blogs, flyers, other journals. Opening it launches the client and syncs from the listed peers. A web gateway can host a "Join" page that opens the app or offers to start on the web. Its **web invite link** has the secret after a `#` (`https://<site>/j/<journal-id>/join#invite=<secret>&entry=<invite-entry-id>`). Browsers don't send that part, so the secret isn't in the gateway's requests or logs. The browser makes `invite_sig` itself.

**Reading vs. posting:** reading a **public** journal requires no membership. Posting depends on admission mode:

| Mode | How a stranger gets in | Fits |
|---|---|---|
| Open | Self-admits; probation applies | Small/niche forums willing to moderate spam |
| Approval | Signs a join request (`member.admit` without invite); pending until `mod.approve` | Most public forums |
| Invite | Needs an invite secret | Closed-ish communities, or public ones using multi-use invites |

**Self-signed admission (works offline / over USB):**
1. `invite.create { invite_pub, uses }` — the inviter makes a random 32-byte secret, turns it into an **invite key** (Ed25519 secret key = `BLAKE3-derive_key("jrnl invite key v1", secret)`), and signs an invite holding only the invite key's public half. They share the link/QR with the secret.
2. `member.admit { invite, invite_sig }` — the **invitee signs their own admission**, and `invite_sig` is the invite key's signature over the `jrnl invite v1` label with journal ID ‖ the joining identity ID. The inviter need not be online.
3. Valid if: invite created in this journal (not inherited by a fork, §7.1) by a member with seats left in their quota; `invite_sig` checks out against `invite_pub`; uses not exhausted **in the admit's own causal past** (two admits made at the same moment may both get in, like the quota leak below — only people holding the secret can cause it, and nobody's membership ever flips after the fact); invite not revoked (revocation cut). Revoking a member also revokes all of their invites (same cut).

**Joining over the network** (public or private alike): the link names the invite entry, so the joiner can sign their `member.admit` at once, with that entry as its parent, before holding any of the journal. They log in to a listed peer carrying the admit (§14.7), which the peer checks like any synced entry; then they fetch the genesis (its hash is the journal ID, so it checks itself) and the founder's identity log, start their copy, and sync the rest. Until they hold the journal they can't check that the peer is a member, which is harmless: they have nothing to leak yet, and everything they receive is validated.

**Why a signature, not the secret itself:** if the admit showed the secret, anyone who saw it could copy it into their own admit at the same moment and, with a lower hash, take the seat. The signature names the joining identity, so it can't be reused, and the secret is never published.

- Invite tree preserved: admission → invite → inviter.
- **Quota counts seats:** the total `uses` across a member's invites must stay within `invite_quota` (so one invite with `uses: 1000` can't dodge it). `uses` is 1–65,535. Mods/admins unlimited. Two of one member's devices inviting at the same moment can go slightly over; that leak is accepted (bounded by device count; mods can revoke).
- **Multi-use invites** (e.g., `uses: 50`) let a mod post one public link; everyone admitted through it traces back to that mod; revoke + prune if it leaks to spammers.
- **Join-request spam:** relay policy may rate-limit join requests and require a **small proof-of-work on join requests only** (never on normal posts).

### 6.7 Private journals (v1: membership-gated sync)
Knob `visibility: public | private`. In a private journal:
- Peers serve journal entries **only to members**: the requester signs a challenge with their device key before the sync layer sends anything.
- The journal link is useless without an invite.
- Admission must be `invite` or `approval`-via-invite — never `open`.
- Gateways/seeds must themselves be members; web access requires a delegated key sign-in.

This is **access control, not cryptographic confidentiality** — data is unencrypted on members' machines (OS disk encryption recommended). A member can always leak content.

**Later: end-to-end encryption** (group keys, re-keying on removal; MLS / RFC 9420). Designed for now: an encrypted body is just a new body format gated by the `protocol` level, so private journals can upgrade without migration.

**Warning:** switching public → private (only by fork or successor, §6.5) cannot recall what was already shared; the client must say so.

### 6.8 Creation flow (client UX — produces ordinary entries)
1. **Name & description** — reminder that names aren't unique; the sigil and ID identify the journal. The founder gets a new identity for this journal unless they choose to carry an existing one (§4.9).
2. **Template:** *Classic forum* (an Admin topic with mod-only posting and a pinned + locked Rules post with editable starter text, plus a General topic) or *Blank*.
3. **Visibility:** public or private.
4. **Admission:** Invite-only (recommended), Approval, or Open (spam warning; unavailable for private).
5. **Probation preset:** Light (1 approved post), Standard (3), Strict (10).
6. **Admins:** prompt to add co-admins — **3 recommended**. Continuing with one admin requires an explicit acknowledgement: *"Single-admin journals can be taken over by anyone who steals that one key. We strongly recommend 3 admins."*
7. **Done:** show the first invite link/QR and the journal's sigil.

---

### 6.9 Admin quorum
A single stolen admin key must only be able to do **reversible** damage.

**Quorum actions** — require signatures from a **majority of current admins** in one entry (`approvals`):
- Adding or removing an admin
- Archiving the journal

(Majority is fixed; there are no quorum settings to change in v1.)

Everything else stays single-admin because it's reversible: topics, knobs, appointing/removing mods, rules posts.

Each approval signs the `jrnl approval v1` label (§13.1), so it covers exactly one action in one journal and can't be replayed elsewhere.

**How approvals work:**
- An approval is `{admin, signer, sig}`: `signer` is one of that admin's **device keys**, and it must hold a cert from the admin allowing `moderate` (so an app key, never a web key), not revoked — checked like any entry's signer (§4.4). Root keys stay offline.
- The entry's **author counts as one approval**: signing the entry is agreeing. `approvals` holds the others.
- **Majority** means more than half of the admins in the entry's causal past. Only approvals from admins who are still admins there count, and each admin counts once.
- **No replays.** Every quorum action carries a random 16-byte `nonce` fact. A quorum action is invalid if one with the same facts is already in its causal past, so old approvals can never be reused after things change. Doing the same thing again needs a new nonce and fresh approvals.
- Time is never checked (timestamps can be faked, §11). Clients may still warn when approvals look old.

Effect: a thief with one admin key can't remove the real admins, can't add sock-puppet admins to win a vote (adding needs majority too), and can't freeze the community. Other admins undo the damage and remove the thief.

| Admins | Majority | Notes |
|---|---|---|
| 1 | 1 | No protection — strongest warning |
| 2 | 2 | Safe from one stolen key; one *lost* key deadlocks the admin set (forking still works) |
| **3** | **2** | **Recommended** — survives one lost key *and* one stolen key |
| 5 | 3 | Large communities |

**Proposals in the journal.** Admins can gather approvals inside the journal instead of passing them by hand. Three entry types carry them. None of them changes the journal's state; they only hold signatures until an admin uses them.
- **`quorum.propose { action, facts, approval }`**: an admin proposes a quorum action. `action` is its entry type (`role.grant`, `role.revoke`, or `journal.archive`), `facts` is its facts with `approvals` left out (so it includes the nonce), and `approval` is the proposer's own approval of it (`signer`, `sig`, as in `approvals`). Valid only if the author is an admin, the facts read as that action, and the approval's signer is the entry's signer and its signature is good.
- **`quorum.approve { proposal, approval }`**: another admin agrees. `proposal` is a `quorum.propose` in its causal past. The same checks apply to `approval`.
- **`quorum.cancel { proposal }`**: the proposer withdraws it. Signatures can't be taken back, so a cancel sticks this way: a quorum action is **invalid** if a cancel of a proposal with the same facts is in its causal past, and so is an approve of a cancelled proposal.
- **Doing it:** when the approvals carried by a proposal and its approves reach a majority, any admin may publish the action itself, with those signatures copied into `approvals`. That entry is checked exactly as above. Clients offer this to the admin whose approval completes the majority, so one click both approves and publishes.
- Proposals are **public to members**, like mod actions. Clients stop showing one once its action, or its cancel, is in their copy. Passing approval blocks by hand still works, for admins who can't sync with each other.

**Stepping down:** any admin or mod may remove their own role alone — a `role.revoke` whose `target` is the signer's own identity needs no approvals and no reason code. A thief can only step down the key they stole, so this gains them nothing.

**Missing admins:** there is no "remove inactive admins" rule. Inactivity can only be judged by time, and timestamps are claims anyone can fake (§11), so such a rule would let one stolen key skip quorum. Instead:
- The client's **community status** page (kept apart from the main view) shows when each admin was last active, and warns before the active admins lose their majority: *"2 of 5 admins have been quiet for months. Replace them while you still have a majority."* Time is fine here — it is a warning, never validity.
- If the majority is already gone, the active admins **fork** with a fresh admin list (§7.1). Members, invite tree, topics, and history carry over.

**Last resort:** if a takeover succeeds, the community forks from a point before the attack (forks carry history up to the split). Content a hijacked admin *pruned* can come back in the fork: authors keep their own pruned bodies (§9.5) and can supply them again.

---

## 7. Forks and archives

Both start with a `journal.genesis` that points backward via `parent`. A **fork** = same history, new governance, clean break. **Archive and continue** = same community, shed bulk.

### 7.1 Forks
```
journal.genesis { name, description, admins, knobs,
                  parent: { journal, split: [head IDs], kind: "fork" } }
```
- **New ID, shared history.** Everything in the causal past of `split` is the fork's **inherited history**. Those entries keep their IDs, signatures, and `log` (the parent's ID, or an older journal's in a fork of a fork). A peer may store them once for all journals or keep a copy in each; v1 keeps a copy.
- **Inherited history is settled.** Each inherited entry gets the verdict the parent would give it if the split and its causal past were all it had. The parent's later entries never count, and the fork's knobs never re-check it. The fork's own entries can't change these verdicts either: genesis is in every fork entry's causal past, so the inherited history is in every fork revocation's causal past (§9.4). Identity logs are the one exception: they belong to people, not journals, so a device revoke or retire cuts in every journal (§4.5).
- **Split heads** are 1–16 entries of the parent journal. They work like `parents`: genesis waits until the peer holds them and their causal past. A split head that is void in the parent is fine; the fork inherits it as void.
- **At most 64 forks in a row.** Checking a fork means checking its parent's history, and its parent's, down the line. A peer follows at most 64 forks of forks; a deeper one is invalid. A successor starts the count over, since it starts from its snapshot, not its parent's history (§7.2, §7.3). This stops a fake line of thousands of tiny forks from wearing out a peer.
- **Starting state.** The fork starts from the parent's state as of the split, with three changes from its genesis: the admins are the genesis `admins` only, there are **no mods**, and the knobs are the genesis knobs. Genesis admins who were not members become members, as in any genesis. Everyone else keeps their place: members stay members, members on probation stay on probation (posts they already made still count), and removed people stay removed.
- **Fresh chains.** Each device starts again at `seq` 0 in the fork (§9.2 step 4). The same `seq` in the parent and the fork is not a fork proof.
- **Links stay inside the fork.** A fork entry's `parents` name only entries whose `log` is the fork (or its genesis). The fork reaches its inherited history only through genesis, so the parent's later entries can't slip in.
- **Old invites don't work.** An admit must use an invite made in the fork itself. Otherwise a public invite link from the parent would let strangers into the fork, even a private one. Carried members can make new invites.
- **Anyone can fork.** A fork only matters if people move to it.
- **Clean break; no merging.** After the split the journals are independent: the parent's later posts, edits, mod actions **and deletes** never flow into the fork (and vice versa). The original community cannot change a fork's history.
- **Authors keep control of their own words**, per journal: authors are carried into the fork as members, so they may `content.edit` / `content.delete` their own entries *in the fork* directly. Nobody can edit or delete anyone else's content, and edit history stays visible — so no one can falsify what someone else said.
- **Private parents:** a fork or successor of a private journal **must be private** (genesis invalid otherwise). A public journal's fork or successor may be private. This is the only way visibility ever changes (§6.5).

| | Carried into a fork? | Notes |
|---|---|---|
| Posts, comments, stars, edits | Yes | By reference; original signatures/authorship |
| Topics | Yes | New admins can reorganize |
| **Members + invite tree** | **Yes** | No re-invites needed |
| Probation | Yes, as it was | Posts already made still count |
| Hides, pins, locks | Yes, as history | New admins can undo |
| Admins | **No** | Listed fresh in the fork's genesis |
| Mods | **No** | A sour fork shouldn't keep the mods it left. New admins may grant again (`role.grant`; wizard checkbox) |
| Knobs | Copied by default | Forker may change |

### 7.2 Archive and continue (replaces "chapters")
One admin quorum action (§6.9) produces:
1. **Successor journal:** genesis with `parent: { journal, split, kind: "successor" }`. Its `admins` are the original's admins at the split. Then a snapshot (§7.3) carrying mods, members + invite tree, topics, pinned posts, and a **chosen history window**.
   - **The window is chosen at each archive**, not by a knob: the client suggests every post active in the last 12 months (`--carry-months N` changes it), plus pinned posts, and admins may add or drop posts by hand. Every carried post comes **with all its shown comments**, so no conversation is cut in half. The snapshot lists the carried posts, and the admins approve exactly that list (step 2). Claimed times only shape the suggestion; validity never depends on them.
   - **Only what was shown at the split comes along:** posts, comments, their edits, and the moves that put posts in their topics. Hidden, held, pruned, or deleted ones stay in the old volume. Stars, locks, and hides start fresh; pins come along.
   - **Members on probation stay on probation**, with the same number of posts needed, but their count starts at zero: the posts that would count stay behind.
2. **Frozen original:** `journal.archive { successor?, snapshot?, final_heads }` makes it read-only. `snapshot` comes with `successor`: the ID of the snapshot's last part (§7.3), so the quorum approves that exact start. The freeze line is `final_heads`, exactly what the admin quorum signed; the archive must have seen them. Every other entry not in their causal past is voided (revocation cut); the client keeps the text and offers to repost in the successor. An entry that has the archive in its past is rejected: its author knew the journal was archived. Good communities say when an archive is coming, so few posts are caught out.
3. **Automatic redirect:** because the archive entry names the successor and its snapshot, clients show *"This journal was archived on <date> and continues in <name>"* with one-click move (members are already carried — no invite). Admins may also pin a farewell post.

- **Archive without a successor** is allowed (a community winding down); it stays readable as long as anyone seeds it.
- **An archived journal is fully frozen.** Nothing new counts after the archive, not even an author's delete: it is the community's finished record, and authors had the journal's whole life to delete. Deletes made before the archive still hold.
- The successor is **the same community, in a new volume**. It keeps the community's name; the client suggests the old name and admins may change it. The client shows an **archived** journal as *"<name> (Archived)"* in lists, so the live volume is the one with the plain name. This is display only: a genesis name is signed and never changes.
- **Volume number:** a successor's genesis words may carry `volume` (≥ 2): the old journal's volume plus one, as the client founding it saw it. A journal with no `volume` is volume 1. Like any words it is a claim, for display only (info and Manage pages show *"Volume 200"*); no rule depends on it. It lets a member see the number without holding every older volume.
- Naming: "journal" is the protocol/code term; the app UI may say "community" or "forum" where clearer.

| | Fork | Archive and continue |
|---|---|---|
| Who | Anyone | Admin quorum |
| Purpose | New governance, clean break | Shed bulk, same community |
| History carried | Everything up to split | Chosen window |
| Original | Keeps running | Frozen, redirects to successor |
| Roles | Reset (optional keep) | Carried |
| Displayed as | Separate community | Same community, new era |

### 7.3 Snapshots
Only successors have snapshots. A fork carries its full history instead (§7.1): anyone can fork, so anyone could write a false snapshot.

Right after a successor's genesis, its creator publishes signed `journal.snapshot` entries: their next entries, one after another (`seq` 1, 2, …, each `prev` the part before). Each part holds at most 64 KB, and a snapshot has at most **64 parts**. Together they list, as of the split:
- **mods;**
- **members**, each with who invited them (the invite tree, so branch revokes still work) and, if on probation, the posts they still need;
- **pinned posts;**
- **carried entries:** every old entry brought along, by ID, oldest first. Topics come along this way too.

Rules:
- **The snapshot is the successor's starting state.** Every other entry in the successor must have the last part in its past.
- **Carried entries** are the old journal's entries the snapshot lists: carried posts, their comments, their topics, edits of any of these, and moves of carried posts (other kinds are ignored). Each keeps its original ID, signature, and `log`. Their own pasts stay behind, so the list's order says which came before which (say, which edit is newer), and they all count as before the successor's genesis. They are checked only for their signature and device (§9.2 steps 1–2, against the old journal) and that the snapshot brings them; they are never judged again, and identity cuts made later don't reach them. In the successor they work like its own posts: people comment and star, and authors edit or delete their own.
- **Newcomers sync the snapshot, the carried entries, and new entries only.** Older history is fetched lazily or never. Members of the old journal join with a link that needs no invite, like a fork's (§7.4); others need an invite to the successor.
- **Trust.** A newcomer can't check a snapshot without the old history, so they trust its creator, just as they would trust the founder of any new journal. Members who hold the old history can check it, and their clients do so automatically. The quorum-signed archive names the successor and its snapshot, so members see that the admins approved this exact start; clients show the redirect only when they match. A false snapshot is signed, provable fraud.

### 7.4 Making forks smooth (client UX)
- **No advertising (§5.4).** Clients never announce, list, or count a journal's forks; peers never relay them. A fork is found when its people share its link, in the parent or anywhere else. Hiding or pruning such a post is a public mod action (§9.5), so bad admins can't bury it quietly. A fork may stay unknown to its parent, but every parent member is a member of the fork (§7.1) and can join if they learn its ID; the fork's admins remove anyone they don't want.
- **Lineage looks back only:** a fork shows *"Forked from <parent> on <date>"*. The parent shows nothing.
- **Joining by link:** a fork's link (`jrnl:<fork id>`) needs no invite: you're already a member through the parent. The client fetches the fork's genesis from a peer, builds the fork from its own copy of the parent, and syncs. Staying in both is fine.
- **Lost-admin banner:** after **6 months** with no admin activity (display-only measure), clients show *"This journal has no active admins."* with a **Start a fork** button.
- **Fork wizard:** name (defaults to parent's), admins (prompt for a second), keep mods (default off), knobs (copied), visibility (locked to private if parent is private). Topics always come along (§7.1); to start without them, make a new journal instead.
- **Admin-count warning** on the admins' page for running the journal, whenever it has fewer than 3 admins: *"This journal has N admins. Losing or leaking one key could lock you out or hand over control."* It is not a banner, so it doesn't follow admins everywhere.
- Anyone can fork an archived journal (e.g., to revive a community).

---

## 8. Content rules

- **Markdown only.** No raw HTML or media files in journals. Images may refer to external links (e.g., imgur). Broken old image links are acceptable.
- **Body rules (validity, every peer):** valid UTF-8; length matches the envelope's `body_len`; text follows the text rules below. Stray `<tags>` are treated as literal text, not rejected. Validity never parses markdown: parsers differ between versions, and peers must always agree. A body that breaks a rule makes its whole entry invalid (§9.7).
- **Text rules (protocol level 1).** Every list here is fixed; it never follows a newer Unicode version, so peers on different software always agree.
  - **Lengths count code points**, not visible characters (whose rules change between Unicode versions). A family emoji like 👨‍👩‍👧 counts as 5. Clients show a live count and say why: *"Too long: 66 of 64. Some emoji count as more than one."*
  - **One-line text** (journal names, topic titles, post titles, display names): no control characters (U+0000–001F, U+007F–009F), no banned invisible characters (below), and not blank — at least one character that is not a space and not banned. There is no other minimum length; clients may nudge (*"Short names are hard to find. Add a few words?"*).
  - **Multi-line text** (descriptions, post and comment bodies, notes): no control characters except line feed (U+000A) and tab (U+0009). Carriage returns are refused; clients convert line endings before signing.
  - **Banned in one-line text:** direction controls U+061C, U+200E, U+200F, U+202A–202E, U+2066–2069; invisible characters U+00AD, U+034F, U+180E, U+200B, U+2060–2064, U+FEFF; Hangul fillers U+115F, U+1160, U+3164, U+FFA0; tag characters U+E0000–E007F.
  - **Allowed on purpose:** zero-width joiner and non-joiner (U+200D, U+200C), which real scripts (e.g. Persian) and emoji need, and variation selectors (e.g. U+FE0F for color emoji). This follows Unicode's security guidance (UTS #39). Lookalike warnings (§5.4) handle spoofing at display time.
  - **Spaces** (for "not blank") are U+0009–000D, U+0020, U+0085, U+00A0, U+1680, U+2000–200A, U+2028, U+2029, U+202F, U+205F, U+3000.
- **Body rules are frozen per `protocol` level.** A body is judged by the rules of the `protocol` level in its entry's causal past. Making a rule stricter needs a new level, so a client update can never turn an old honest post into a "bad" one.
- **Render (both clients):** markdown parser with raw HTML disabled (e.g., comrak); escape all output; gateway sends strict CSP. **Links:** only `http`/`https` links become clickable; any other scheme (`javascript:`, `data:`, …) is shown as plain text. This is a rendering rule, not a validity rule.
- **Checked image syntax (protocol level 2):** an image is eligible for inline display only when its Markdown title is `jrnl-image:blake3:<64 lowercase hex digits>`, for example `![board](https://img.example/board.jpg "jrnl-image:blake3:…")`. The digest is BLAKE3 of the exact image bytes in the response body; clients request no HTTP content encoding. A missing or malformed title makes the image an ordinary link. The title is metadata and is not shown. The app's small **Check images** link appears only when the draft contains image syntax; activating it fetches and checks up to 10 images at a time, then adds or updates their digests. It does not fetch while the person types. The gateway always shows links only.
- **Link privacy:** images never load while a post is collapsed. At protocol level 1, images are links only. At level 2, if the journal's `images` knob allows it, a reader may click to load a checked image (§13.4), or opt in locally to load checked images when posts are opened. The automatic setting is off by default and is separate for each journal. Loading tells the image host the reader's IP address and when they read the post. The app re-fetches the image, checks its saved digest, decodes it in Rust, and displays a resized static PNG through a temporary in-memory `blob:` URL. Automatic loads run at most two at a time. Queued loads are dropped and active fetches are canceled when their post closes. Its CSP allows `blob:` only for images. A local setting can always be stricter than the journal setting.
- **Image fetches (desktop app only):** HTTPS only; redirects are refused. The URL path must end in `.png`, `.jpg`, `.jpeg`, `.gif`, or `.webp` (case-insensitive), and the file signature must agree; the response type is not trusted. The client rejects a host if any resolved address is not public, and connects only to a checked public address, to block local-network requests and DNS rebinding. It caps the response at 10 MiB and the decoded image at 16 megapixels. No SVG. A timeout applies. A failed, changed, unsupported, or over-limit image stays a link with a short reason; authors can edit the post or comment. Images are decoded and resized in Rust away from the page thread, kept in memory only, and shown as static PNG previews; animated GIFs show their first frame. The app allows temporary `blob:` URLs for images only. Exact timeout, resize, and cache caps are implementation limits and may be tightened by clients.

---

## 9. Validity rules

**Principle:** an entry's validity is a pure function of **the entry + its causal past** (plus later revocation cuts, §9.4, and covering entries, §9.7). Never of arrival order, local clock, or peer-local state. Two peers with the same entries always reach the same verdict. A peer that lacks something it needs (a parent, an identity log, a body) gives **no verdict yet** — it waits; it never guesses.

### 9.1 Validity vs. relay policy
- **Validity** — protocol law, identical everywhere. Invalid entries are dropped and never relayed. An entry rejected for its envelope has no effect on any other entry's verdict. (A bad body is different: it is kept as proof, §9.7.)
- **Relay policy** — local choice of what to store/forward (rate limits, spam heuristics, storage caps). May vary between peers without causing divergence.

### 9.2 Validation pipeline
1. **Structural** (envelope alone): canonical encoding, known version, required fields and facts per type, hash = ID, signature valid. Size limits are checked on `body_len`, before any body is fetched.
2. **Identity** (identity log): device key certified by current root; cert scope covers journal + action; cert not revoked as of causal past.
3. **Authorization** (journal causal past): role permits action; target exists; target state allows it (e.g., post not locked).
4. **Per-device chain**: within each journal, each device's entries carry a sequence number and reference that device's previous entry: the first is `seq` 0 with no `prev`; each later one has `seq` one more than its `prev`, which must be the same device's entry in this journal (its `log` is this journal; entries inherited by a fork never count, §7.1). Two entries whose envelopes pass (whatever their bodies) with the same sequence number = **cryptographic proof of misbehavior** (the key is in someone else's hands): **both are void**, anything that device builds on either waits, and the proof is kept against the **device** (like a bad-body proof, §9.7). The owner recovers by revoking the device. This prevents backdating. An entry rejected for its envelope, or still waiting, never counts toward a fork: peers that dropped it must reach the same verdict as peers that saw it. Each entry of a fork is checked as if that fork were not there, so voiding one side can't undo the fork. Bodies never matter here, so peers with and without a body agree.
5. **Body** (§9.7): the body matches `body_hash` and passes the body rules (§8), unless the entry is covered by a delete, prune, or hide.

### 9.3 Authorization table
| Entry | Who | Conditions |
|---|---|---|
| Genesis | Founder | First entry; defines knobs |
| Rules update (knobs, rules posts) | Admin | |
| Add/remove admin, archive journal | **Admin quorum** | Majority of current admins' signatures in one entry (§6.9) |
| Quorum propose / approve | Admin | Carries the author's own approval (§6.9) |
| Quorum cancel | The proposer | |
| Snapshot | Fork/successor creator | Immediately after its genesis |
| Topic create / edit / archive | Admin | |
| Add/remove moderator | Admin | |
| Pin, lock, move, hide | Moderator+ | Reason code required |
| Approve | Moderator+ | No reason code |
| Prune | Admin | Reason code required |
| Revoke member (with optional sweep / branch) | Moderator+ | Reason code required |
| Admit member | Member with invite quota, or mod (approval mode) | Per admission knob |
| Post | Member, Probation | Topic allows it |
| Comment | Member, Probation | Post exists and not locked |
| Edit | Original author | Target is author's own content |
| Star / unstar | Member | Probation stars valid but uncounted |

### 9.4 Concurrency
- **Rule 1 — Revocations cut.** Revocation-type entries record the latest entries the author had seen (their causal past). Any entry requiring the revoked right that is **not in the revocation's causal past** is void, regardless of claimed parents:

  | Revocation | Voids, if not in its causal past |
  |---|---|
  | `member.revoke` (with its branch) | the removed people's entries |
  | `member.leave` | the leaver's entries beyond each device's `seq` in its cut |
  | `role.revoke` (incl. stepping down and admin removal) | that person's entries that needed the role |
  | `mod.lock` | new comments on that post |
  | `invite.revoke` | admits that used that invite |
  | `id.device_revoke` | that device's entries not in its cut's causal past (§4.5) |
  | `id.retire` | all that identity's entries not in its cut's causal past |
  | `journal.archive` | every entry not in the causal past of its `final_heads` (§7.2) |

  - **Clashing revocations** take effect in causal order; concurrent ones go lower hash first. A revocation voided by one ahead of it never takes effect (e.g., mutual admin removal: exactly one side wins).
  - **Void entries stay as links.** A void entry keeps its place in the history, so honest entries that list it as a parent are not stuck, but it has no effect: it counts for nothing, grants nothing, and needs no body (§9.7). It never vanishes without a trace: clients show a marker in its place saying why it is void (e.g., *"withdrawn: this device was reported lost on <date>"*), with its words one click away if this peer has them, like a hide. An entry that *targets* it (a comment on a void post, a star, an edit) is judged as if it never existed. The one exception is an admin's `mod.prune` (§9.5), so words a thief posted can still be removed. Only an entry that would otherwise pass becomes void or waits for its body; one that fails its own checks is rejected.
- **Rule 2 — Deterministic tiebreak.** Otherwise: if one entry has the other in its causal past, the later wins; if truly concurrent, **lower hash wins**. (Edits keep both versions in history.)
- **Settings are settled one at a time.** For knobs and topic fields, each setting gets its own tiebreak: concurrent changes to different settings all apply. Exception: for `protocol`, the highest level wins (§13.4).
- Mutual admin removal resolves by tiebreak technically (Rule 1, clashing revocations); socially → fork.
- **Facts beat choices; earlier choices beat later ones.** This settles every conflict between the rules above:
  - **Facts** always hold: a fork (§9.2 step 4) and a body that is missing or bad (§9.7). Nobody decides them.
  - **Choices** are revocation cuts (Rule 1). They are settled one at a time, in causal order; concurrent ones go lower hash first. A cut takes effect only if its revocation is in the final result, and only where it would not undo a fact or a cut settled before it. Where it would, the later cut loses there; the revocation itself still stands.
  - **Nothing counts unless its own entry is in the final result.** A cut whose revocation is waiting, rejected, or void has no effect.
  - Example: a revocation sits on an entry whose body is missing. The revocation waits, so its cuts wait too. When the body comes, the cuts apply. Peers may be behind each other, never in disagreement.
  - Example: a hide covers a post whose body is missing (§9.7). A revocation that saw the post but not the hide would cut the hide, which would uncover the post, which the revocation needs. The cut loses on the hide; the revocation stands.

### 9.5 Hide, prune, delete

| | Who | Body kept? | Reversible? | Shown as |
|---|---|---|---|---|
| **Hide** | Mod | Yes | Yes | "Hidden by ~name: reason" with reveal toggle |
| **Prune** | Admin | No (author keeps a copy) | No | "Removed by ~name: reason" |
| **Delete** | Author | No | No | "[deleted by author]" |

- **Hide** is the default, gentle tool: content stays one click away. Communities that never want to remove anything can use only hide.
- **Replies go out of sight with their post (display).** When a post is hidden, pruned, or void, its replies don't show until the reader asks: a closed drawer in the app, "Show N comments" on the web. They don't come up in search either. Nothing is removed: the replies belong to the people who wrote them, and stay unless their authors delete them or an admin prunes them. (A "prune with replies" admin option could come later if communities ask; it is left out for now because it removes other people's words in bulk.)
- **Prune** drops the body for good (e.g., spam, or content the community won't carry). Envelope kept, body dropped. Prune is an admin power checked by transparency and forks, not by the protocol judging content.
- **Authors keep proof.** When your content is pruned, your own client keeps your copy, marked "removed by an admin", and does not serve it to peers. The kept envelope (signed by you, holding `body_hash`) plus the signed prune entry let anyone check: *this exact text was in the journal, and this admin removed it, on this date, with this reason.* Neither side can fake it. The client can export this proof.
- **Pruned content can return in a fork** whose history doesn't include the prune: the author supplies the body, and it's accepted because it matches `body_hash`.
- **Local disk setting — "Don't keep bodies of hidden posts":** a user may drop bodies of hidden content from their own machine. This is a local storage choice, gives no one power over anyone else, and is **off by default** (desktop, seeds, gateways), so the network keeps the evidence needed to check for mod abuse.
- **Personal hide / mute** (client-side only, no entry; nobody is told): any user can hide a post or mute an identity for themselves. Like petnames, these give no one power over anyone else.
  - **Hide a post** (just for me): it drops out of your topic lists and you get no notices about it. Kept in that journal's local settings.
  - **Mute a person:** kept once per client, not per journal, since one identity is the same person everywhere. Their posts drop out of your lists; their comments fold to one line (*"A comment from someone you muted · Show"*) so threads keep no holes; no notices from them (§12).
  - **Mods still see the queue:** posts waiting for approval show even from people you muted, marked *(muted)*, so muting never leaves someone stuck waiting.
  - A person's page shows *Muted · Unmute*; your page lists what you muted and hid, to undo.
- **No shadowbans.** Every mod action is a public signed entry; the affected person can always see they were hidden and why.
- **Ban lists are per journal.** Each community manages its own members and approvals; one journal's bans never reach another.

### 9.6 Author deletion
- `content.delete { target }` — valid only if signed by the original author's identity (any valid device), **while they are a member**. Once removed (revoked or left), you can no longer edit or delete your old posts; leaving with `delete_content: true` is the way to take your words with you.
- Covers **all versions** (original + every edit).
- Deleting a post removes its title and body; **comments remain** (they belong to others). Letting a post's author erase its replies would be a censorship tool: post, let people argue, delete to wipe the criticism.
- **How a deleted post looks:** it drops out of every topic list. Opened by direct link, it shows "[deleted by author]" in place of the title and the opening words, with the comments collapsed behind "Show N comments".
- **Final:** no undelete. After deletion, new comments, edits, and stars on the target are invalid. Author may repost.
- **Per journal:** a delete applies only in the journal where it is issued. It does not propagate into forks (forks are a clean break); authors may delete separately in each journal where they're a member.
- **Leaving:** `member.leave { delete_content, cut }` — leave the journal, optionally deleting everything authored there (`delete_content: true` works like a `content.delete` of every post and comment they wrote in the leave's causal past). `cut` lists each device's last sequence number (deterministic scope). Leaving also drops any role you hold. Rejoining requires a new invite, and you come back as a plain member.

**Peer obligations** on receiving a delete or prune: drop the body; stop serving it; purge it from the SQLite index and FTS; keep relaying the tombstone. Gateways send their pages as `no-store`, so no HTTP cache keeps the words. **Exception:** on a prune, the author's own client keeps its copy (not served, not indexed for others), per §9.5.

**Honest limit:** deletion removes content from honest peers only. It cannot recall copies a malicious peer kept, screenshots, or personal backups. Delete dialog wording: *"Removes this from everyone running the standard software. Copies others already made can't be recalled."*

### 9.7 Bodies and validity
Validation needs only facts, which live in the envelope (§13.1). Words live in the body. But a bad body must never get in, so:

- **Pending until checked.** An entry with a body has no verdict until its body arrives and passes §8. A bad body makes the whole entry invalid — it is never stored or shown. Entries that depend on a pending entry wait too (bounded pending buffer, §14.3).
- **Covered entries.** If a valid `content.delete`, `mod.prune`, or `mod.hide` (directly or by a revoke sweep) targets the entry, the envelope is valid **without** its body: nothing is shown anyway. This is what lets a new member accept old deleted, pruned, or hidden posts whose bodies are gone. Covering is permanent: a later unhide does not undo it. If the body of an unhidden entry later arrives and fails §8, the body is refused and shown as "content unavailable"; the entry stays valid.
- **Same verdict everywhere.** An entry is valid if (its body passes) **or** (it is covered). A peer that rejected an entry for a bad body and later sees a covering entry fetches the envelope again through normal sync. Peers can be *behind* each other, never in disagreement.
- **Bad-body proof.** The signed envelope plus a body that matches `body_hash` but breaks §8 is proof of misbehavior that anyone can check alone (like a reused sequence number, §9.2). A peer that finds one keeps it, passes it on (`PROOF`, §14.11), drops the peer that sent it, and shows mods the proof. The proof points at the **device**, not the identity: a stolen device key must not be able to ruin its owner. Penalties stay with people — mods `member.revoke` locally; the owner revokes the device or `id.retire`s.
- **No consensus needed.** Every check is deterministic from signed data. Peers never vote; they only need the data.

---

## 10. Integrity (tamper resistance)

- Every entry is serialized canonically, hashed (hash = entry ID), and signed by the author's device key.
- Any modification breaks the signature → rejected by every honest peer; it cannot propagate.
- Entries reference parents by hash → history cannot be silently rewritten or reordered.
- Mods cannot alter content — only add their own signed hide/lock/etc. entries.
- Local SQLite is a cache: clients can re-verify signatures on display (Ed25519 verify is cheap) or rebuild the index from the journal.
- **Not protected by signatures:** withholding (mitigate by syncing from multiple peers), stolen keys (revocation + short web certs), truth of content.

---

## 11. Time

- Timestamps are **author-claimed**, used for **display and sorting only**, never for validity — except:
  - An entry's timestamp may not be earlier than its parents' or its device's previous entry (bounds backdating to "just after the latest thing you'd seen").
  - Certificate expiry is checked against the claimed timestamp; faking it requires forking your own device chain → detected.
- **Display clamp:** displayed time = min(claimed, now). Future-dated entries get no sorting boost.
- Clients may record **first-seen** time locally and display "written Tue · arrived Thu".
- No external timestamp anchoring (out of scope).

---

## 12. Offline & local sync

- All entries are signed locally at creation; syncing is just delivery.
- Sync over internet (iroh), **local network** (iroh local discovery — hostels, field days), or **sneakernet** (journal file on USB).
- On reconnect, if an offline entry was voided (e.g., thread locked meanwhile), the client explains why and **preserves the text as a draft**.
- Warn before long offline periods if a web cert will expire.

---

### 12.1 Notifications

**Computed locally.** Every member already holds the journal, so a notification is just the client noticing newly synced entries that concern you. No server.

| Event | Detected by |
|---|---|
| Reply to your post | `comment.create` whose `post` is yours |
| Quote of your comment | comment whose `quotes` includes yours |
| Mention | your identity ID in the entry's `mentions` |
| **Mod action on your content** | hide / prune / lock / move targeting your entries — **shown with the reason** (no silent moderation) |
| Someone joined via your invite | `member.admit` referencing your invite |
| Probation approval / graduation | `mod.approve`, or computed graduation |
| Journal events | archive (with successor), new fork, a role granted to you |
| Activity on a watched post | comment on a post you watch |

**Mentions** use a structured field, not text parsing (nicknames aren't unique; proquints are 32 bits):
- Optional `mentions: [Id]` (full identity IDs) on posts, comments, and edits; the text carries a placeholder rendered as petname/nickname + sigil.
- **The placeholder is `@[n]`**, where `n` counts from 1 into that entry's `mentions` list: in *"thanks @[1], ask @[2]"*, `@[1]` is the first ID listed. Each reader sees their own name for that person (petname, else the name they give themself, else their `~name`) with the sigil, linked to their page. `@[n]` with no `n`th entry, or inside code, shows as plain text. People never type or see the placeholder: the writer picks someone after typing `@`, and the box shows a readable label such as `@Sam`, which becomes `@[n]` on send. The label is never saved, since it may be the writer's private petname; editing turns placeholders back into labels. The list, not the text, decides who is notified.
- Max **10** mentions per entry.
- No notification from **muted** identities or **probation** members (until they graduate).
- **Edits don't re-notify** existing mentions; only newly added mentions notify.

**Delivery:**
- Online with the app open: live iroh sync → notifications within seconds.
- App closed: nothing until next sync; on launch, a catch-up summary (*"While you were away: 12 replies, 3 mentions, 1 mod action"*).
- v1 shows notifications only inside the app (the bell). OS pop-ups and background sync from the system tray are a v2 candidate.

**Settings (local):** per-journal level — all activity / replies & mentions (default) / none; watch/unwatch posts (your own posts auto-watched); read state local (cross-device sync later).

**Mobile push: out of scope for v1.** (Future direction if needed: a content-free wake-up relay or UnifiedPush; the app builds notifications locally after syncing.)

### 12.2 Journals on this computer

Which journals a client keeps is **local** and never signed: removing one is not leaving it, and no peer hears about it. (Leaving is `member.leave`, §6.)

From a journal's info page, at the bottom, a member may:
1. **Put it away:** it leaves the journal list and stops syncing, but stays on disk, unchanged. A **"Put away journals…"** list (from the journal picker) shows these, each with **Bring back**: it returns to the list and syncs again, as before.
2. **Delete it from this computer:** its folder goes (entries, bodies, index, local settings), and so does this computer's key for that journal's identity. The client asks first, and says plainly that it can't be undone here. The identity's log stays (it is shared with other journals and other people's copies). Coming back means joining again with an invite, as a new identity, like anyone new.
   - **A shared key stays.** A fork or new volume you joined uses the same identity as its parent, so one key can serve several journals here. The key is deleted only when no other journal on this computer (put away or not) uses that identity; the client says which journals keep it. A deleted key's seed branch is never used again, so a new identity is truly new.

The journal you have open can't be put away or deleted while it is open; the client opens another first. A journal that is the parent of a fork or new volume you hold may be put away; deleting it only stops you building new forks of it here.

---

## 13. Entry format & schema versioning

### 13.1 Envelope (common to every entry)
```
Entry {
  v:        u16          // envelope version (starts at 1)
  log:      Id | null    // which log: a journal ID or an identity ID (null only in a log's first entry, see below)
  type:     text         // e.g. "post.create"
  tv:       u16          // version of that type's body schema
  author:   Id | null    // identity ID (null only in id.inception, see below)
  signer:   PubKey       // device key (journal logs) or root key (identity log)
  alg:      u8           // signature algorithm (1 = Ed25519) — inside signed content to prevent downgrade
  seq:      u64          // per-signer sequence number within this log (identity logs: whole log, §4.3)
  prev:     Id | null    // this signer's previous entry in this log (identity logs: the previous entry, §4.3)
  parents:  [Id]         // causal heads seen, max 16
  ts:       u64          // claimed time, ms since epoch (display only; see §11)
  facts:    map          // type-specific facts: everything validation needs (below)
  body_hash: Id | null   // hash of the detached Body; null when the type has no words
  body_len: u32          // byte length of the encoded Body; 0 when there is none
}
sig: bytes               // signature over the "entry" label + entry ID (see Signing labels)

Body {                   // stored alongside the envelope, not inside it
  nonce:    bytes(16)    // random; prevents confirming guesses about deleted content
  content:  map          // type-specific words
}
```

- **Signing labels.** Every signature covers a fixed label first, then the data: `label bytes ‖ 0x00 ‖ data`. A signature made for one purpose can never be reused for another — e.g., a peer can't pass off an entry ID as a login challenge and get it signed. Labels:

  | Label | Data | Used for |
  |---|---|---|
  | `jrnl entry v1` | entry ID | every entry, journal and identity log (§13.1) |
  | `jrnl challenge v1` | journal ID ‖ challenger's nonce ‖ own nonce ‖ challenger's node ID ‖ own node ID | private journal login (§14.7) |
  | `jrnl approval v1` | journal ID ‖ entry type ‖ hash of the action's `facts` with `approvals` left out | admin quorum approvals (§6.9) |
  | `jrnl invite v1` | journal ID ‖ joining identity ID | invite signatures in `member.admit` (§6.6) |

  New purposes get new labels; a label is never reused or changed.
- **Facts vs. words.** A field is a **fact** if any validity check needs it; facts go in the envelope's `facts` map and are kept forever. Everything else is **words** — what a person wrote — and goes in the body, which can be dropped (delete, prune, local storage choice). Mentions and quotes are words: if the body is gone, the client renders them as deleted, like the rest of the text.

- **Entry ID** = hash of canonical encoding of the envelope (everything except `sig`); stored as **1-byte hash-algorithm tag + 32-byte digest**.
- **Detached body:** the envelope commits to `body_hash`, not the body. Bodies can be dropped (delete/prune) while the envelope, signatures, DAG links and per-device chains stay verifiable. The nonce makes deleted short content unguessable from its hash.
- **First entries can't name themselves.** A journal ID is the hash of its `journal.genesis`, and an identity ID is the hash of its `id.inception`, so those entries can't contain their own ID. In `journal.genesis`, `log` is null. In `id.inception`, `log` and `author` are both null. The ID is the entry's hash. Null `log` or `author` in any other entry type is invalid.
- The tables below list each type's **facts** (envelope `facts` map) and **words** (body `content`). Unknown fields in either are ignored but preserved (§13.5).
- **Everything is addressed by the hash of the entry that created it:** journal ID = genesis entry ID; topic ID = `topic.create` ID; post ID = `post.create` ID. No separately generated UUIDs; IDs are unforgeable.
- **Canonical CBOR** (RFC 8949 deterministic encoding): shortest integer forms, sorted map keys, definite lengths only, **no floats anywhere**, **small integer map keys** on the wire (field names in this spec map to integer keys in a registry; saves ~50 bytes/entry, which matters for stars).

### 13.2 Identity log entry types (signed by root key unless noted)
| Type | Facts | Words |
|---|---|---|
| `id.inception` | `root_pub`, `next_root_hash` (pre-rotation) | — |
| `id.rotate` | `new_root_pub`, `next_root_hash` — **signed by the new root key** (`new_root_pub` = signer); the hash of `new_root_pub` (§4.1) must equal the current `next_root_hash` | — |
| `id.retire` | `cut: [Id]` — signed by root or pre-committed next key; identity permanently retired | — |
| `id.device_cert` | `device_pub`, `kind: app \| web \| seed`, `label`, `journals: [Id] \| "*"`, `actions: [text]`, `expires` | — |
| `id.device_revoke` | `cert`, `cut: [Id]` | — |
| `id.profile` | — | `display_name` (≤64), `bio` (≤500) |

### 13.3 Journal entry types (signed by device keys)

**Structure & governance**
| Type | Facts | Words |
|---|---|---|
| `journal.genesis` | `admins: [Id]`, `knobs` (all of them), optional `parent: {journal, split: [Id], kind: fork \| successor}` | `name` (≤64), `description` (≤500), `volume?` (successors only, ≥ 2; display only, §7.2) |
| `journal.knobs` | partial `knobs` update (never `visibility`; `protocol` only as current + 1); must change something | `name?` (≤64), `description?` (≤500) |
| `role.grant` | `target` (a member), `role: admin \| mod`; for `admin`: `nonce`, `approvals: [{admin, signer, sig}]` meeting quorum (§6.9). Getting a role graduates you from probation | — |
| `role.revoke` | `target`, `role`, `reason_code`; for `admin`: `nonce`, `approvals: [{admin, signer, sig}]` meeting quorum (§6.9). Stepping down (target = own identity) needs no reason and no approvals. No `cut`: its own causal past is the cut (§9.4) | `note?` |
| `topic.create` | `post_rights: members \| mods` | `title` (≤100), `description` (≤500), `order` (u16) |
| `topic.update` | `topic`, `post_rights?`, `archived?` (an archived topic takes no new posts; its posts still take comments); must change something | `title?`, `description?`, `order?` |
| `journal.snapshot` | `part`, `of`, any of `mods` / `members` / `pinned` / `carried` (§7.3) — successors only, by their creator, right after genesis | — |
| `journal.archive` | `successor?`, `snapshot?` (with `successor`: its snapshot's last part), `final_heads: [Id]`, `nonce`, `approvals: [{admin, signer, sig}]` meeting quorum — freezes the journal (§7.2) | — |
| `quorum.propose` | `action` (`role.grant`, `role.revoke`, or `journal.archive`), `facts` (that action's facts without `approvals`), `approval: {signer, sig}` by the entry's signer (§6.9). Changes no state | — |
| `quorum.approve` | `proposal` (a `quorum.propose` in its causal past, not cancelled there), `approval: {signer, sig}` by the entry's signer. Changes no state | — |
| `quorum.cancel` | `proposal`, by its proposer. Makes the action, and approves of it, invalid once in their causal past | — |

One genesis format covers a **new journal**, a **fork** (`parent.kind = fork`), and an **archive successor** (`parent.kind = successor`).

**Genesis rules:** it is the journal's first entry (`seq` 0, `prev` null, no `parents`). It lists every knob; code never fills in defaults, so changing a default can't change what an old journal means. `admins` includes the founder (the entry's `author`), has no repeats, and holds at most 16. Every other entry of the journal lists at least one parent, so genesis is in every entry's causal past. A fork or successor genesis still has no `parents`; it reaches its parent journal only through `parent.split` (§7.1). The founder and the genesis admins are **members from the start**: never on probation, with no inviter — they are the roots of the invite tree.

**Membership**
| Type | Facts | Words |
|---|---|---|
| `invite.create` | `invite_pub`, `uses` (1–65,535) — signed by inviter | — |
| `invite.revoke` | `invite` — by the inviter or a mod (mods include `reason_code`). No `cut`: its own causal past is the cut (§9.4) | `note?` |
| `member.admit` | `invite?`, `invite_sig?` (both or neither) — **signed by the joining identity**. With an invite: admitted per §6.6, in any admission mode. Without: a join request, pending until `mod.approve` (approval mode) or immediate (open mode) | — |
| `member.revoke` | `target` (must hold no role), `reason_code`, `sweep: none \| hide \| prune` (default none; `prune` needs an admin), `branch: bool` (default false) — §6.2. No `cut`: the revocation's own causal past is the cut (§9.4) | `note?` |
| `member.leave` | `delete_content: bool`, `cut: [{signer, seq}]` (each of the member's devices and its last counted `seq`) — signed by the leaving member | — |

**Content**
| Type | Facts | Words |
|---|---|---|
| `post.create` | `topic` — not an archived topic | `title` (≤200), `body` (markdown), `mentions?: [Id]` |
| `comment.create` | `post` — not deleted | `body`, `quotes?: [Id]`, `mentions?: [Id]` |
| `content.edit` | `target` — always the original post or comment, never an earlier edit; by the original author's identity (any device) | `title?` (posts only), `body`, `mentions?: [Id]` (only newly added mentions notify) |
| `star.set` | `post`, `on: bool` | — |
| `content.delete` | `target` — original author only; final; covers all versions (§9.6) | — |

**Moderation** (all except `mod.approve` and the undo direction require `reason_code` as a fact; optional `note` ≤500 chars as words — §6.2)
| Type | Facts | Words |
|---|---|---|
| `mod.pin` | `post`, `position: u16 \| null` (null = unpin) | `note?` |
| `mod.lock` | `post`, `locked: bool`. No `cut`: the lock's own causal past is the cut (§9.4) | `note?` |
| `mod.move` | `post`, `to_topic` | `note?` |
| `mod.hide` | `target` (post or comment), `hidden: bool` | `note?` |
| `mod.approve` | `target`: a join request, a probation post/comment, or a member's identity ID (graduates them now) — no `reason_code` | `note?` |
| `mod.prune` | `target` (post, comment, or a mod action's note) — **admins only**; peers drop body, keep envelope (§9.5) | `note?` |


### 13.4 Knobs
```
knobs {
  protocol:            u16      // feature level the journal requires (see 13.5)
  visibility:          "public" | "private"
  admission:           "open" | "invite" | "approval"
  invite_quota:        u16      // invites per member; 0 = mods/admins only
  probation_posts:     u16      // approved posts needed to graduate
  probation_approval:  bool     // probation posts/comments need approval before showing?
  post_max_bytes:      u32      // posts and comments
  archive_warn_bytes:  u64      // warning only; never blocks posting
  images?:             "off" | "click" // protocol level 2 and later
}
```

| Knob | Default | Range / options | Notes |
|---|---|---|---|
| `protocol` | creating client's current level | ≥ 1 | Only goes up, one step at a time: `journal.knobs` may set it only to current + 1. If concurrent bumps differ, the highest wins |
| `visibility` | public | public / private | Private = membership-gated sync (§6.7). Set in genesis only; changes need a fork or successor, public → private only (§6.5) |
| `admission` | **invite** | open / invite / approval | Open warns about spam; not allowed when private |
| `invite_quota` | **5** | 0–255 | Mods/admins unlimited |
| `probation_posts` | **3** | 0–50 | 0 = no probation. Counted in approved posts, never days. Each member's bar is the value when they joined (§6.4) |
| `probation_approval` | **true** | bool | Applies to posts and comments. When off, every post counts toward graduation |
| `post_max_bytes` | **32 KB** | ≤ 64 KB | Checked against the envelope's `body_len` (posts, comments, edits), so it can be checked before the body is fetched |
| `archive_warn_bytes` | **256 MB** | any | Warns admins to consider archive-and-continue; never blocks posting. Small phone-friendly communities may set 64 MB |
| `images` | **off** | off / click | Protocol level 2 and later. `off` shows image links only. `click` lets readers load checked images by clicking or by opting in to automatic display in their local settings. A reader's local setting may be stricter, never looser |

`journal.knobs` may also update `name` and `description`.

### 13.5 Versioning rules
1. **Never rewrite old entries.** Validators support every envelope and type version that ever existed — archived journals must stay verifiable forever.
2. **Additive optional fields don't bump `tv`.** Unknown fields are **ignored but preserved** (they're part of the signed bytes).
3. **Breaking body changes bump `tv`**; validators handle each `tv` explicitly.
4. **New entry types are gated by the journal's `protocol` knob** (keeps validity deterministic):
   - A new type is valid only in journals whose `protocol` level includes it.
   - Admins raise the level via `journal.knobs` — a visible, deliberate act.
   - Clients below a journal's level go **read-only** with "this journal needs a newer version."
   - Old clients may still **relay** entries they can't validate (relay policy), so they don't partition the network.
5. **New knobs are gated by the journal's `protocol` knob.** Level 1 journals do not have an `images` knob, and clients treat their image links as ordinary links. A level 1 journal may raise `protocol` to 2 in a `journal.knobs` entry; that entry may also set `images` to `off` or `click`. If it does not, `images` starts as `off`. A new level 2 journal lists `images` in genesis. The `images` setting only changes display policy; it never changes entry validity. Clients that do not understand protocol level 2 follow rule 4 and become read-only, but may relay entries.
6. **Envelope `v`** changes only for fundamental format changes; same never-rewrite rule.
7. **Release numbers are separate.** A release (like `0.2.0`, from `Cargo.toml`, shown by `--version` and in the app) names a build of the software, not a format. The format numbers are the envelope `v`, each `tv`, the journal file's `file_version` (§13.7), the wire versions in `HELLO` (§14.11), and the `protocol` level. A release may raise any of them, but it must still read everything older. Before 1.0, a release that changes what peers agree on raises the middle number (`0.1` → `0.2`); fixes raise the last one.

### 13.6 `x.*` extension namespace
- Reserved for community/client extensions (e.g., a community-defined `x.solved`).
- Valid if structurally sound, signed by a member, and within size limits.
- **Never affect core state** (roles, membership, visibility, sorting). Clients may display or ignore them.
- Keeps the core simple while letting communities build their own features.

### 13.7 Journal file format
```
magic "JRNL" | file_version u16 | [ u32 length | entry CBOR | sig ]...
```
Append-only, length-prefixed (a torn write loses only the last entry). One envelope file per journal. SQLite index rebuilt from it. Body store and sync traffic compressed with zstd (forum text compresses ~3–4×).
- Numbers are big-endian. `file_version` is 1. `length` counts the entry CBOR plus the signature, and is checked against the entry size limit (§13.8) before anything is read.
- On open, a last record that is cut short or does not open (a crash mid-write) is trimmed off. A bad record anywhere else is an error, and the file is left as it is.
- Only one program writes a journal file at a time (file lock).

**Identity logs** are kept once per client, not once per journal: a shared folder holds one file per identity, in the same format as a journal file. One person in many journals has one log, and a revocation reaches every journal at once. Exports and archives carry copies of the identity logs their entries need.
- **Profile words:** next to each log, the body of that identity's latest `id.profile` (its display name and bio) is kept, and nothing older. A body is taken in only if it matches the latest profile's `body_hash` and its words follow the rules (§13.2, §8); otherwise it is ignored and the person shows without a display name. Exports carry these bodies with the logs.

**On a client**, each journal has its own folder:
```
journals/<journal id>/
  journal.jrnl   placed entries: accepted ones, void ones kept as links, and bad-body proofs
  pending.jrnl   entries with no verdict yet (waiting for a parent, identity log, or body)
  refused.jrnl   entries rejected for their envelope, newest 1,000 only; local, never synced
  bodies/        this journal's bodies
  kept/          your own pruned bodies (§9.5); never served or indexed
  index.sqlite   the index (can be deleted and rebuilt)
```
- An entry with a bad body (§9.7) stays in the journal file with its body, as proof. It can still take part in a fork (§9.2), so dropping it would make peers disagree.
- Each journal keeps its own bodies, even when a fork has the same ones: a delete in one journal must not remove the body from its fork (§9.6). A body is kept only if a known entry names its hash.
- When a delete or prune is accepted, the body is dropped from `bodies/` (§9.6). If it was your own entry and an admin pruned it, the body moves to `kept/` instead. A body is dropped only when every entry naming its hash is deleted or pruned, so copying someone's body hash can't be used to remove their words. Bodies of deleted or pruned entries are not taken in again.
- Pending holds at most 10,000 entries waiting for a parent or an identity log. Entries waiting only for their body don't count: their envelopes already passed every check, so only members can make them. When the cap is reached, new entries that would wait for a parent or identity log are dropped, and sync brings them again later. Entries already waiting are never pushed out.
- Verdicts are always worked out again from all the entries. An entry stays in the journal file even if a later entry changes its verdict (e.g., a revocation cut makes it void).
- The index is made fresh each time a journal opens: an old index file is deleted, never read, so the code never parses a database file it didn't just write (§15.3).
- **Exports** (for USB sticks and other offline sharing) are a folder in the same formats: `journal.jrnl` (the placed entries, without bad-body proofs), `identities/` (the identity logs those entries need), and `bodies/` (bodies we hold; never `kept/` ones, and never removed ones). Importing treats every file as untrusted: entries and identity logs go through full validation, every body is checked against its hash, and only the identity logs and bodies the journal's entries need are taken in. Reading an export never changes it.
- The refused log is for mods and debugging. It holds envelopes only; the reason can be found again by judging the entry against the journal.

Bodies are stored separately from envelopes (a body store keyed by `body_hash`). Archives are envelope files plus a separate body store; removing a body for a delete/prune never changes any envelope or hash — archived journals respect deletions too.

### 13.8 Protocol limits (journals may only lower these via knobs)
| Thing | Limit |
|---|---|
| Whole entry | 64 KB |
| `parents` | 16 |
| Post title | 200 chars |
| Display name | 64 chars |
| Device label | 64 chars |
| Admins per journal | 16 |
| Journal name | 64 chars |
| Journal description | 500 chars |
| Topic title | 100 chars |
| Topic description | 500 chars |
| Mod note | 500 chars |
| Mentions per entry | 10 (no repeats) |
| Quotes per comment | 10 (no repeats) |

**Rough capacity** (~420 B envelope overhead per entry, before compression):

| Entry | Approx. size |
|---|---|
| Comment (~80 words) | ~1 KB |
| Post (title + ~250 words) | ~2 KB |
| Star | ~0.45 KB |

| Community | Daily activity | Growth/day | 256 MB lasts | 1 GB lasts |
|---|---|---|---|---|
| Small club | 3 posts, 20 comments, 10 stars | ~30 KB | decades | decades |
| Active hobby forum | 30 posts, 300 comments, 200 stars | ~450 KB | ~1.5 years | ~6 years |
| Large community | 300 posts, 5,000 comments, 5,000 stars | ~8 MB | ~1 month | ~4 months |

SQLite and signature verification handle GB-scale journals easily on desktop (Ed25519 ≈ 50k+ verifies/sec/core). The real constraints are phones and first-time download — addressed by snapshots and partial replication.

---

## 14. Sync protocol

### 14.1 Transport & sessions
- **iroh QUIC** between peers (identified by node key), ALPN **`jrnl/1`**. TLS 1.3 is mandatory; connections are authenticated to node keys.
- **One connection, many journals**: each subscribed journal uses its own streams.
- Session: `HELLO` (versions) → `SUBSCRIBE { journal }` per journal → for private journals, mutual membership challenge (§14.7) before any data.

### 14.2 Peer discovery (in order)
1. Peers listed in the journal link (bootstrap)
2. **Peer exchange** — connected peers share known peers per journal (`PEERS`, only inside a subscribed session, so after the login for a private journal; at most 64 at a time). A client remembers at most 64 peers per journal. It never forgets a peer just for being unreachable (a laptop asleep overnight must be found again): each miss in a row doubles the wait before the next try, up to once an hour, and reaching the peer resets it. At startup it tries every known peer once. When the list is full, a new peer replaces the one with the most misses, but never one that answered last time; so fake node IDs cost at most one dial an hour each, and can't push out peers that answer.
3. DHT topic keyed by journal ID
4. Local-network discovery (iroh) — hostels, field days
5. File import (USB etc.) — same validation pipeline

Seeds do **not** require an open port: iroh hole-punches and falls back to relays (relays see only encrypted traffic + metadata; self-hostable). Opening a UDP port just improves direct connectivity.

A node ID alone doesn't say where that node is. v1 uses iroh's defaults: number0's public relays, and their DNS lookup from node ID to current address. Those servers see which node IDs are online and traffic metadata, never content. Using your own relay and local-network discovery come later.

**Re-sync.** New entries spread by gossip in seconds (§14.4). As a backstop, every 2 minutes, plus a random wait of up to 30 seconds so peers don't all come at once, a client syncs each journal with 3 of its peers, not all of them:
- the peer with the best score, and
- 2 more picked at random, so no one peer can hide entries from us (§14.9), and peers with low scores still get a turn.

A peer's score says how often it has been up to date lately. After each sync we start, the score moves a quarter of the way toward 1 if the peer lacked none of the entries we have placed, or toward 0 if it lacked one or couldn't be reached. Our waiting entries don't count: peers may rightly drop or refuse those. A new peer starts at ½. Scores are kept only in memory while the client runs, one for each known peer (so at most 64 per journal). A score isn't a judgment of the peer: a busy seed that many people sync with will often score high, and a laptop that was asleep will score low for a while. Blocked peers are skipped. Peers we couldn't reach get their next try when their wait is over (above), on top of these 3; until then they are skipped. At startup every known peer is tried once (above), and that gives the first scores. Fewer than 3 known peers: sync with all of them.

### 14.3 Two-tier sync: envelopes, then bodies
- **Envelopes sync completely, in causal order** — small (~420 B plus facts); they hold every fact validation needs (10k entries ≈ 4 MB).
- **Bodies stream newest-first** — checking a body is a hash check plus the body rules (§8), so order doesn't matter. An entry's verdict waits for its body unless the entry is covered (§9.7). A post's title is in its body, so bodies are fetched in this order: non-content entries (journal, topics, members), then posts newest-first, then comments and edits newest-first. The post list fills in from the top before any comments load.
- Entries whose parents, author identity log, or body haven't arrived wait in a **bounded pending buffer**.

New-member experience:
1. Genesis + snapshot → topics and member list visible immediately.
2. Envelopes since snapshot (seconds) → post list appears, titles loading.
3. Bodies newest-first → recent posts readable almost at once; older fill in.
4. Pre-snapshot history (fork parent / archived predecessor) fetched lazily, only if you scroll there.

### 14.4 Reconciliation
- **Catch-up: Negentropy** pairwise over envelope IDs (few round trips even for tens of thousands of entries). Negentropy orders by timestamp for range-splitting efficiency only — claimed timestamps still never affect validity.
- **Live: gossip** — per-journal topic swarm (iroh gossip); new entries arrive in seconds. Missed gossip is harmless; the next reconciliation fills gaps.
- **Identity logs** of all authors sync alongside each journal (tiny; requested by identity ID with `WANT_LOG`). A peer sends at most 1,000 entries of one log, and each must belong to that log. `LOG` also carries the body of the log's latest `id.profile`, if the peer has it (at most one body), so display names travel with the log. A body whose hash matches no profile in the log is misbehavior.
- **Known logs stay fresh:** a log can grow after a peer first fetched it (a revoke, a rotation, a new display name). After `SUBSCRIBED`, each side sends `LOG_HEADS`: for each member of the journal whose log it holds, that log's last entry and whether it holds the latest profile body. The other side asks (`WANT_LOG`) for each log it also holds but whose head it lacks, or whose profile body it lacks when the sender has it. Heads for logs the receiver doesn't hold are ignored; those logs are fetched when needed. **When a log grows, entries refused for lack of a cert are judged again**, so it never matters whether an entry or its cert came first (§9).

### 14.5 Replication modes (local setting)
| Mode | Envelopes | Bodies | Use |
|---|---|---|---|
| **Full** (desktop default) | All | All | Normal use; helps serve others |
| **Recent** | All since snapshot | Last N days + own + watched + all non-content entries (journal name, topics, profiles); older on demand. Every body is downloaded and checked once (§9.7), then may be dropped | Low-storage devices, future mobile |
| **Seed** | All | All | Always-on boxes (Raspberry Pi); accepts connections |

Every mode keeps all envelopes, so validity is never compromised.

### 14.6 Deletes & prunes in sync
- Tombstones relay like any entry.
- Peers never request bodies of deleted/pruned entries; requests for them get `GONE`.
- A delete arriving after the body is held → purge body, index, and FTS.

### 14.7 Private journals
- **Mutual challenge** at subscribe: each side signs the other's nonce (plus a nonce of its own and the journal ID) under the `jrnl challenge v1` label (§13.1) with its device key, and presents its cert chain; the other verifies current membership. (Mutual, so you don't leak *your* posts to a non-member either.) The label means a login signature can never be used as an entry signature.
- **Bound to the connection.** The signed data includes both sides' iroh node IDs, which the QUIC connection already proves. Without them a non-member could relay: connect to Alice and to Bob at once, pass Alice's nonce to Bob, and hand Bob's signature back to Alice. With them, Bob's signature names the Bob–Mallory connection, so Alice refuses it on hers.
- **The cert chain is the whole identity log** (at most 1,000 entries). A device key means something only by walking the log: inception, any rotations, the device cert, and no later revoke or retire. The checker merges the log it is given with its own copy, so leaving out a revoke the checker already knows doesn't help. A log is small: a cert per device, the odd revoke or rotation, profile updates.
- **Who may log in:** a current member, with a device the log certifies for this journal, not revoked, and not expired by the checker's own clock. Any action counts, `sync` included, so seeds log in (§14.8). The clock is fine here: a login is access, not validity (§11).
- **Joining a private journal.** A new member's `member.admit` isn't on any peer yet, so to them the new member isn't a member. `AUTH` may carry the sender's own `member.admit`; the checker validates it like any synced entry first (its invite is already in the journal). An admit that fails is misbehavior. One that counts now but is undone later (say a concurrent invite revoke) is caught by the re-check below.
- Revoked members are refused at the next session. Open sessions re-check membership after each batch of entries they take in, and end the session when the peer is no longer a member. Whatever was sent before that can't be recalled (§6.7).
- Unauthenticated peers get `HELLO` and nothing else.

### 14.8 Seeds
- **Sync-only certificates:** device certs may grant only the `sync` action. A seed's key can hold and serve data but cannot post, star, or moderate — a stolen seed key can't act as anyone.
- Private-journal seeds need their own member identity (typically a sync-only device cert from an admin).
- **Operator hardening guidance:** unprivileged user; systemd sandboxing or container; expose only the one UDP port; run nothing else on the box. Public-journal seeds hold only public data anyway.

### 14.9 Abuse & resilience
- **Size check before download** (length-prefixed; >64 KB refused unread).
- **Peer scoring:** bad signature / forged hash / oversize / undecodable = misbehavior → disconnect + deprioritize; no honest peer sends these. An entry that is well-formed and signed but breaks a journal rule is **not** misbehavior by itself: an honest peer may relay it because it holds an identity log or revocation we don't have yet (refusals aren't always final). Such rejections are counted per peer, and only many of them slow down or drop the peer. Merely *unknown* entries (newer protocol) are not penalized — stored and forwarded up to a quota (relay policy).
- Per-peer / per-IP rate limits; join-request proof-of-work.
- **Withholding defense:** sync from **≥3 peers** when possible; compare heads; fetch anything one peer advertises that others lack.
- **Snapshot spot-checks:** full-history clients verify snapshots; others sample claims (membership, roles) against available history.

### 14.10 Efficiency
zstd on streams (with output caps, §15.3); batched envelopes; parallel body fetches from multiple peers.

### 14.11 Messages

Each message is a 4-byte length, then one canonical CBOR map:
`{0: kind, 1…6: fields}`. A message is at most 1 MiB, and every list has a
cap. Both sides check the caps, when sending and when reading. Kind numbers
are never reused.

```
 0 HELLO        { versions }                   (≤16)
 1 BYE
 2 SUBSCRIBE    { journal }                    → SUBSCRIBED | NO_JOURNAL | CHALLENGE
 3 SUBSCRIBED
 4 NO_JOURNAL   (also the answer to a non-member: private journals say nothing more)
 5 UNSUBSCRIBE
 6 RECONCILE    { negentropy msg }             (over envelope IDs; ≤512 KiB)
 7 WANT         { part: envelope | body, ids } (≤1024 IDs)
 8 ENTRIES      { envelopes }                  (≤1024)
 9 BODIES       { bodies }                     (≤1024)
10 GONE         { ids }                        (asked for, but deleted or pruned)
11 WANT_LOG     { identities }                 (≤256) → LOG
12 LOG          { identity, entries, profile? } (one identity's log, and its latest profile body; §14.4)
13 ANNOUNCE     { ids }                        (new entries; the only thing sent by gossip)
14 PEERS        { node IDs }                   (≤64; only in subscribed streams)
15 PROOF        { envelope, body }             (bad-body proof, §9.7)
16 CHALLENGE    { nonce }                      (private journals, §14.7)
17 AUTH         { nonce, device, sig, identity, log, admit? }
18 DONE         (nothing left to ask or offer; a one-shot sync ends when both have said it)
19 LOG_HEADS    { heads: [{ identity, head, profile }] } (≤1024; each log's last entry, and whether we hold its latest profile body; §14.4)
```

All but HELLO and BYE belong to one journal's stream, which starts with
SUBSCRIBE. In a private journal, both sides send CHALLENGE and AUTH before
SUBSCRIBED. The signature covers both nonces and both node IDs, so it can't
be replayed on another connection. AUTH's log is the sender's whole identity
log (≤1000 entries). `admit` is the sender's own new member.admit, for
someone joining with an invite.

---

## 15. Threat model & security

### 15.1 Assume every peer is hostile — members included
- **Authentication proves identity, not good behavior.** A member running a modified or reverse-engineered client gets exactly the same scrutiny as a stranger at the parse and validation layers. Membership grants access to data, never trust from the code.
- **Never trust the sender's validation.** Any client can sign anything; every receiver independently enforces every rule.

### 15.2 Data-only protocol — nothing executes
Primary defense against an attacker "leaving something behind":
- The protocol **never carries code**: no scripts, plugins, macros, binaries, or software updates. Client updates come only via the app's own signed update channel, never through a journal.
- **No media in the journal** → no image/video decoder is used to validate or sync journal data. The desktop app may decode a bounded external image only after a person clicks **Check images** while writing or when the reader chooses to load an eligible image under the rules in §8. The gateway never fetches or decodes images.
- **No unsolicited fetching:** images load automatically only after a reader opts in, a post is opened, and the journal allows images. Clients never generate link previews or fetch other URLs from content. Links open only on click, with confirmation showing the real domain (punycode for lookalike IDNs).
- `x.*` extensions are data only; no client executes code from a journal.
- The only thing that persists is **validated, size-capped, canonically encoded text**. Rendering happens fresh on each display (no persistent rendered-HTML cache across versions), so a renderer bug fixed in an update neutralizes old malicious entries automatically.

### 15.3 Pipeline hardening
**Parsing:** strict bounded decoder — size check before read; reject non-canonical CBOR (also blocks hash-ambiguity tricks); parse into typed structures; depth/length limits everywhere. Cap decompressed output (zip-bomb protection). Bound every graph walk (≤16 parents, indexed lookups, capped pending buffer, bounded reconciliation rounds).

**Code:** Rust with `#![forbid(unsafe_code)]` in our crates; minimal dependencies audited with `cargo-audit`, `cargo-deny`, `cargo-vet`; **fuzz every parser in CI** (`cargo-fuzz`: CBOR, envelopes, Negentropy messages, markdown).

**Privilege separation** (OpenSSH / Chrome pattern):
- **Sync process:** iroh, parsing, validation. Low privilege; access to the journal directory only.
- **UI process (Tauri):** receives only validated data over a minimal IPC channel.
- A bug in network-facing code lands an attacker in a sandbox with nothing worth having.
- *Not built: sync runs inside the app's process for now. We might change this later (TODO.md).*

**Webview:** markdown rendered to HTML **in Rust** (raw HTML disabled), then sanitized (e.g., `ammonia`) before reaching the webview. Strict CSP — no inline scripts, no remote content. The webview never navigates to remote URLs; Tauri IPC is an explicit allowlist.

**Storage:** parameterized SQL only; SQLite defensive mode, extension loading disabled, untrusted schema. **Never open a database file received from anyone** — sneakernet imports are journal files through the same pipeline.

### 15.4 Limiting rogue members
- Roles cap the damage: hostile members can spam (moderation handles it); hostile mods' actions are public and reversible (mods can only hide); admins remove them.
- Scoped certs: sync-only seed keys, no mod powers on web keys, short-lived web certs.
- Equivocation (conflicting sequence numbers) and bad bodies are provable and auto-flagged (§9.2, §9.7).
- Peer scoring and local node-key blocklists.

### 15.5 Out of scope for code defenses
Valid-but-abusive content (spam, harassment, phishing links) is moderation's job, assisted by link-domain confirmation and lookalike warnings.

---

## 16. Open questions

None — protocol level 2 image display uses temporary `blob:` URLs for sanitized PNG previews.

Out of scope for v1:
- End-to-end encrypted journals (MLS) — planned via `protocol` level; v1 private journals use membership-gated sync.
- Passkeys.
- Media hosting.
- Directories / discovery features (communities advertise themselves).
- Mobile push notifications.
- Desktop OS notification pop-ups and system-tray background sync (a v2 candidate, §12.1).
- Protocol-level "mark as solution" or other per-community features.
- Social recovery (guardians) — rejected as ripe for abuse; lost identities start over.
- IP address masking (users handle this themselves).

---

## Appendix A — Prior art / references
- **Secure Scuttlebutt (SSB)** — per-user signed logs, gossip, pubs. Lessons: availability, multi-device, replication scope.
- **PZP** (SSB successor, formerly PPPPP) — local-first, P2P, 64 MB replica cap principle.
- **Matrix** — room as replicated event DAG.
- **Nostr** — signed events over relays; Negentropy sync.
- **ActivityPub / Lemmy** — federated Reddit-style forums.
- **Bluesky / AT Protocol** — portable identity, stackable labelers.
- **Willow** — P2P data stores with native deletion.
- **iroh** — key-addressed QUIC networking with hole punching.
- **KERI** — pre-rotation for key compromise recovery.
- **Urbit** — sigils + `@p` pronounceable names; scarce identity.
- **Lobste.rs** — invite trees with accountability.
- **Zooko's triangle** — names: human-meaningful / secure / decentralized, pick two → petnames.
