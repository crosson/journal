# PLAN.md

Build in this order. Do one step. Test it. Stop and report.

Each step lists "Done when". All checks in CLAUDE.md must pass too.

---

## Step 0: Set up the project

Make the Cargo workspace and folders from CLAUDE.md. Add CI.

Done when:
- `cargo build` works on an empty workspace.
- CI runs fmt, clippy, test, and `cargo deny` (license allowlist: MIT, Apache-2.0, BSD, ISC, CC0, public domain, Unicode-3.0).
- Every crate has `#![forbid(unsafe_code)]`.

## Step 1: Core basics (SPEC §13)

In `core`: IDs, envelope, body, canonical CBOR, hashing, signing.

Done when:
- An entry can be built, signed, encoded, decoded, and checked.
- Non-canonical CBOR is rejected.
- Floats are rejected.
- Test vectors are saved in `tests/vectors/` and pass.
- A fuzz target exists for the decoder.

## Step 2: Identity (SPEC §4)

Seed phrase, root key chain, device certs, rotation, revocation, `id.retire`.

Done when:
- A seed makes the same keys every time.
- A device cert lets a device sign; a revoked one does not.
- Rotation only works with the pre-committed next key.
- A retired identity can't sign anything new.
- Sigil and proquint name come out the same every time for the same ID.

## Step 3: Journal rules (SPEC §5, §6, §9)

Validation for every journal entry type. This is the biggest step. Split it into small pieces:

1. Genesis, knobs, topics
2. Members, invites, probation
3. Posts, comments, stars, edits, deletes
4. Mod actions (hide, prune, pin, lock, move, approve)
5. Roles and admin quorum
6. Concurrency rules (revocation cut, lower-hash tiebreak, per-device chains)

Done when:
- Each entry type has tests for allowed and not-allowed cases.
- Feeding the same entries in shuffled order always gives the same result.
- Reusing a sequence number is caught and flagged.

## Step 4: Storage (SPEC §2, §13.7)

In `store`: journal file, body store, SQLite index.

Done when:
- Entries survive a restart.
- Deleting the SQLite file and rebuilding gives the same index.
- A cut-off write only loses the last entry.
- Delete and prune remove the body and the search index entry.
- SQLite runs in defensive mode with extensions off.

## Step 5: Command-line tool

In `cli`: make an identity, make a journal, post, comment, list, export, import.

Done when:
- Two users can share a journal by copying a file (USB-style) with no network.
- A tester can follow a short script to try every feature from Steps 1–4.

## Step 5b: Speed

Check only what is new, instead of re-reading the whole journal for each entry. Stop storing each entry's full past.

Done when:
- The fast checker gives the same answers as `build_journal` on every test, in any order.
- A 100,000-entry journal opens in seconds and takes a new entry in milliseconds.
- Memory stays small enough for a laptop at that size.

## Step 6: Sync (SPEC §14)

In `sync` and `daemon`: iroh, peer discovery, Negentropy, gossip, private journal challenge.

Done when:
- Two machines sync a journal over the network.
- A new member sees post titles first, then bodies, newest first.
- A private journal sends nothing to a non-member.
- Bad entries get the peer dropped.
- Fuzz targets exist for every network message.

## Step 7: Forks and archives (SPEC §7)

Forks, snapshots, archive-and-continue.

Done when:
- A fork carries members and history, and the parent's later changes don't reach it.
- A new member can join from a snapshot without old history.
- An archived journal is read-only and points to its successor.

## Step 8: Desktop app (SPEC §3, §5.4, §12.1)

Tauri app. Talks only to `daemon`.

Done when:
- The app never touches the network itself.
- Markdown is made into HTML in Rust and sanitized before display.
- Strict CSP; no remote content.
- Sigils, petnames, lookalike warnings, and notifications work.
- Creation wizard and fork wizard work.
- A status bar along the bottom shows what the app is doing with the
  open journal: opening it, syncing it, or offline. While a journal opens
  and the page is still empty, the page says so too, so a large journal
  never looks blank or frozen. Measure where the time goes on big
  journals, so we know what to speed up later.
- A Windows build runs, and syncs with the Linux app on another machine
  on the same network.

## Step 8b: Fill out the app

Do what people need in the app, so they never need the CLI. This also
shows what the web client will need.

Done when:
- A passphrase can be shown, both boxes at once, on Windows and Linux.
- Mods see posts and comments waiting for approval and approve them, and
  can let a member off probation.
- Your sigil at the top right opens your page: name and bio, your role,
  backup words, changing your passphrase, and your devices in this
  journal.
- App device certs get renewed before they expire (SPEC §4.4): quietly
  whenever you type your passphrase, by a Renew button, and with a
  warning 30 days before.
- Anyone can open a journal's info page: admins and mods, members, your
  role, sync status with counts of peers (known, reached lately), where
  it was forked from or continues in, and an invite if you may make one.
  It also shows when the journal started and who founded it, its
  settings, counts of posts, comments, and members, recent activity, and
  its size next to the archive warning size.
- Admins manage the journal in the app: topics, roles (mods, admins with
  approvals, stepping down), removing members, knobs, archive and
  successor, and the missing-admin warnings (SPEC §7.4). With two or more
  admins, proposals and approvals travel inside the journal (SPEC §6.9);
  copy and paste stays as a fallback.

- A new volume keeps the community's name, and the old one shows as
  "<name> (Archived)". The info and Manage pages show the volume number
  (SPEC §7.2).
- From a journal's info page you can put it away (off the list, no sync,
  kept on disk) or delete it from this computer, and bring put-away
  journals back from the picker (SPEC §12.2).

Adding a second desktop as the same person comes in step 9, with the
same pairing a browser uses. So does "I lost this device" (SPEC §4.5):
pairing records which cert in each journal belongs to which machine, so
one click can revoke a lost machine everywhere.

## Step 9: Web client (SPEC §3, §4.4)

Browser access with 30-day web keys.

Done when:
- A browser can pair with the desktop app and post.
- Web keys can't do mod actions.

Built in this order:

- **9a, read-only pages:**
  1. The `web` crate, settings, safety headers, and a front page.
  2. Follow public journals with no identity and no keys.
  3. Topics and post lists.
  4. One post with its comments, names, and sigils.
  5. Search.
  6. Caps on connections and slow visitors.
  7. The operator's look (CSS, header, footer), and a short hosting guide.
  8. Boxed ads.
- **9b, pairing and posting** from the browser (SPEC §3, §4.4):
  1. The spec.
  2. Judge refused entries again when their author's log grows.
  3. App: pair a browser, list them, turn one off.
  4. Web: the key and the pair code, and seeing the yes.
  5. Web: post and comment.
  6. Web: star, edit, delete.
  7. Web: sign up, with the 24 words. In pieces:
     a. Browser keys: BLAKE3 (a pinned copy of `@noble/hashes`), the 24 words, root key 0, checked against the Rust code with test vectors.
     b. Gateway: take identity entries (inception, profile, cert) and the join, with sign-up caps.
     c. The sign-up page, for journals anyone may join.
     d. Renew the browser's 30-day cert on a visit.
  8. Web: invite links. In pieces:
     a. Browser: the invite key from a secret, and `invite_sig`, checked against the Rust code.
     b. Gateway: joins that carry an invite, for a new sign-up and for someone signed up on the site already.
     c. Web: the invite page (uses, link, Copy).
     d. Web: the join page (join as you, sign up here, or the app link).
  9. App: type in your words to move over. In pieces:
     a. Daemon: rotate to the next root.
     b. Daemon: import from a web client: follow the journal, find the identity, rotate, app cert, turn off the devices not kept.
     c. App: the first screen (make or import), and the import screens.

The web client is a simple first draft on purpose. People who want more control use the app.

## Step 10: Hardening (SPEC §15)

Make what we have safe and solid before a first release. No new features.

Built in this order:

- **A. Announce new entries (SPEC §14.4).** Gossip announce was built in step 6, but nothing calls it, so new posts spread only on the 2-minute re-sync. Each app write command announces through one shared helper; the gateway announces after each hand-in. Tests: two peers with the re-sync timer set to an hour still see a post within seconds, and a test fails if a write command doesn't announce.
- **B. Retry a failed first follow.** When the gateway (or the app) fails to fetch a journal the first time, it never tries again until restarted. Retry with a growing wait, and show "not reached yet" instead of nothing. Test: a peer that comes online late is still followed.
- **C. Fuzz every parser.** Five targets exist (`decode`, `wire`, `session`, `reconcile`, `markdown`). Add the ones missing:
  1. `jrnl:` links (`read_link`).
  2. The gateway's JSON write requests (prepare, hand in, sign up, renew).
  3. The gateway's settings file.
  4. The journal file and identity log readers (store).
  5. Whole entries through validation (envelope, then checker).
  Fix what they find. Each crash found becomes a normal test.
- **D. Run the checks in CI.**
  1. Each fuzz target runs for a short time on a schedule (nightly Rust). A few seeds per target are kept in the repo (`fuzz/seeds`); the grown corpus is kept in the CI cache, not the repo.
  2. The browser key test (`tests/js/keys_test.js`) runs on each push.
  3. `cargo audit` and `cargo vet` run beside `cargo deny`. Start `cargo vet` by trusting what we use today, then check each new crate.
- **E. Security review.** Go through SPEC §15 one line at a time and write down, for each rule, where the code does it and which test proves it. Things to look at first:
  1. Bad peers (§15.4). Today a peer that breaks the wire rules is ignored for an hour, and a peer we can't reach is tried less and less often (backoff). Build on that: say what counts as misbehaving (bad messages, bad signatures, floods), ignore repeat offenders for longer, and let a person block a node by hand. Automatic blocks last only while the app is open (see TODO later: the app as a book); a block made by hand is saved.
  2. Equivocation and bad bodies auto-flagged (§15.4, §9.2, §9.7): check what is built, and build what is missing.
  3. Caps everywhere (§15.3): sizes, depths, pending buffers, reconcile rounds.
  4. The webview: CSP, IPC allowlist, no remote navigation.
  5. One strict hex reader. Today keys must be lowercase hex, but IDs and signatures in web requests also take capitals and spaces. Use one function everywhere that takes lowercase hex digits only, so each value has one form.
  For each gap, fix it here or move it to TODO later with a line in SPEC, as you decide.
- **F. Release versions.**
  1. One version for everything (the workspace, the app's `tauri.conf.json`), with a test that they match. Semantic versioning under 1.0 for now.
  2. Show it: `journal --version`, `journal-web --version`, and a version line in the app.
  3. A `CHANGELOG.md`, a few plain lines per release.
  4. A git tag like `v0.2.0` starts a release build for Linux and Windows and attaches them to a GitHub release.
  5. A few lines in SPEC on how release numbers relate to the format versions (wire `VERSIONS`, file version, `protocol` level): a release may raise them, but must still read everything older.
- **G. Explore: load on busy journals.** Ideas, not promises. Each node already talks to at most 64 peers, but some costs still grow with the journal, and seeds that everyone lists get the most traffic. With 100,000 members, a seed could get about 800 syncs a second from the 2-minute re-sync alone. Try these, measure, and keep what helps:
  1. Limit how many syncs a node answers at once, in total and per peer (relay policy, SPEC §9.1).
  2. On the re-sync timer, sync with a few random peers, not all 64, and add a little random delay. Gossip already brings new entries fast.
  3. Keep the sorted list of entry IDs ready instead of building it for every session (`sync_items`), and build the reply outside the journal lock.
  4. Keep a connection to a peer open for a while instead of dialing again for each sync.
  5. Spread load off seeds: once a node knows enough other peers, sync with the link's peers less often.

Done when:
- New posts reach online peers within seconds, not minutes.
- Every parser has a fuzz target, and all of them run in CI.
- `cargo audit` and `cargo vet` are clean, and run in CI.
- The security review is written down, and each issue is fixed or moved to TODO later.
- A tagged release builds the app for Linux and Windows.

## TODO later

Ideas that came up along the way. Not a promise: things we might do, or that someone could send as a pull request.
- A second desktop as the same person, and "I lost this device" (was step 9c).
- Web: lost your browser data? Type your 24 words on the web to sign in again (SPEC §4.4).
- App: join more journals as an identity brought over from the web. Today an import brings one journal.
- The app as a book: it syncs while open, and when closed nothing runs. SPEC §15.3 asks for sync in a separate low-privilege process; today it runs inside the app. Decide how the app runs sync, then update SPEC to match. No background process.

### Post-quantum cryptography review

Do this before version 1.0, since 1.0 is when the formats stop changing. Start with the network connection: iroh's key exchange may not be post-quantum yet, so private journals' traffic could be recorded now and read later. Entry signatures can switch later through the `alg` field.
  
Review Journal's cryptographic design against the NSA's [Immediate Actions: Push Toward PQC](https://media.defense.gov/2026/Dec/01/2004039413/-1/-1/0/CSA_Immediate_Actions_Push_Toward_PQC.PDF) and [Executive Order 14412, Securing the Nation Against Advanced Cryptographic Attacks](https://www.federalregister.gov/documents/2026/06/25/2026-12909/securing-the-nation-against-advanced-cryptographic-attacks), along with current NIST PQC standards and guidance. Treat these as technical inputs to the project review, not as a claim that Journal is subject to federal requirements.
  
Inventory and assess each cryptographic use, including Ed25519 signatures, BLAKE3 hashing and key derivation, BIP39 seed handling, and iroh's QUIC/TLS transport security. Check algorithm identifiers and versioning, signed historical data, device and root key rotation, network key establishment, and the implications of future end-to-end encryption. Evaluate standardized PQC or hybrid options for security, interoperability, wire and storage size, performance, and a safe migration path for existing journals.
  
Done when:
- The inventory and assessment are documented, with risks and recommendations for each use.
- The review concludes whether changes are needed; if so, it includes a migration plan that preserves verification of existing data and avoids downgrade or algorithm-confusion risks.
- Required design or implementation follow-up is added to the plan with compatibility tests and updated test vectors identified.

