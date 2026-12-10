# To do later

Ideas for a later release. Not part of the PLAN.md steps. Not a promise:
things we might do, or that someone could send as a pull request.

## Secrets in memory

- Done: the seed, keys, passphrases, and the copies made on the way are
  wiped when dropped (`zeroize`). Still not wiped: the 24 words while the
  app's page shows them (browser memory), and any copy Rust makes when it
  moves a value. Both are best effort; a seed in memory is only as safe
  as the computer.

## Disk

- Done: deleted and pruned words leave no trace in the journal folder's
  files (index, its WAL, body store, journal file); a test scans every
  file for them. Pruned words you wrote stay in `kept/`, as proof (SPEC
  §9.5). Still possible: the file system or an SSD keeps old blocks until
  they are reused. No program can promise more; full-disk encryption is
  the answer there, and users choose that themselves.

## Try it by hand (done)

- Done: the app synced between two machines on the same network, and
  after time offline (the peer back-off fix came out of this).

## Desktop app

- Lookalike warnings (SPEC §5.4, PLAN step 8 "done when") are put off.
  Petnames do most of the work. Ideas when we come back: bigger sigils
  with more colors (7×7 and more colors is about 30 bits, up from 19, so
  a fake is much harder to make; this changes SPEC §4.7 and every sigil),
  or warnings only for nicknames once they exist (hand-made confusables
  table, no new crate).

## Features

- A second desktop as the same person, and "I lost this device" (was step 9c).
- Web: lost your browser data? Type your 24 words on the web to sign in again (SPEC §4.4).
- App: join more journals as an identity brought over from the web. Today an import brings one journal.
- The app as a book: it syncs while open, and when closed nothing runs. SPEC §15.3 asks for sync in a separate low-privilege process; today it runs inside the app. Decide how the app runs sync, then update SPEC to match. No background process.

## Sync

- Keep a connection to a peer open between syncs, instead of dialing
  again each time (PLAN.md 10G, idea 4). Skipped for now: on a big
  journal, many long-lived connections could fill the connection tables
  of NATs and stateful firewalls. Dialing costs little next to the sync
  itself today. Measure before trying again.
- Show each peer's score on the info page, if people want to see it.

## Images in posts

Show images (PNG, JPEG, GIF, WebP) linked in a post's Markdown. Images
are web links only; journals never hold image files. This changes the
"no auto-loading of images" rule, so write it into SPEC first.

- Journal knob `images = off | click` (off by default). It only tells
  apps how to show posts; it never makes an entry invalid, since rule
  checks never read Markdown. Knob tied to the journal.

- Each reader can be stricter: never show, or ask each time. A setting tied to the user, does not overwrite the journal's knob or preference. So if the Journal has images off, the client cannot turn it on for that journal. But if the Journal has images on, the client's ME setting could still keep it off.

- Click to load, naming the site first. Loading an image tells its
  server your IP address and when you read the post.

- The author's app puts the image's hash in the post. Readers don't
  show an image whose bytes changed, so what mods saw is what all see. Be careful with performance of this, how a hash is generated should be smart. Generating a hash of a large image might be extra resource crunching we dont need.

- The app's Rust side fetches, checks, decodes and re-encodes the image,
  then hands it to the page. The page's CSP stays `img-src 'self'`.
  Needs a new dependency (the `image` crate): ask first.

- Limits: HTTPS only; no SVG; type from the file's first bytes; size,
  width x height, and GIF frame caps; a timeout; few redirects; no
  local or private addresses (check after the name lookup).

- Keep it fast: decode in the background, never on the page's thread.
  Shrink to display size (say 1600 px wide) when re-encoding; decode
  the full size only on "view full size". Keep recent images in a small
  memory cache (say 50 MB). GIFs: cap frames, show the first frame with
  a play button. Size cap about 10 MB (phone photos are big). Decide how to handle links to photos too large.

- Keep images in memory only, never on disk.

- Web gateway: show the link only, at least at first.

- Use case: RC members share photos of their soldering for advice.
  Today they'd upload to an image site first.

   

  ## Build

- One test program per crate. Each file in a crate's `tests/` folder
  builds as its own program (146 in all), which makes `target/` big and
  linking slow. Merge each crate's tests into one program, with the old
  files as modules: 146 programs become 7. Until then, run `cargo clean`
  (in the repo and in `fuzz/`) after each merged PR.

## More platforms

Today a release builds the desktop app for Linux and Windows.

- Mac: Tauri builds for Mac too. Apple asks for a paid developer
  account to sign the app, or Mac users see a warning and must allow
  it by hand.
- iPhone and Android: Tauri can build phone apps, but phones can't
  keep syncing in the background the way a desktop can. Work out how
  a phone takes part (maybe sync only while open, like the desktop).
- Installers (.msi, .deb, AppImage) instead of plain program files.
- Code signing on Windows, so SmartScreen doesn't warn on first run.
- Ship the license notices of the libraries we use (for example with
  `cargo-about`).
- Build the app with Tauri's `custom-protocol` feature. Today releases
  are Tauri "dev" builds. They work only because `tauri.conf.json` has
  no `devUrl`; adding one would give released apps a blank window.

## Post-quantum cryptography review

Do this before version 1.0, since 1.0 is when the formats stop changing. Start with the network connection: iroh's key exchange may not be post-quantum yet, so private journals' traffic could be recorded now and read later. Entry signatures can switch later through the `alg` field.

Review Journal's cryptographic design against the NSA's [Immediate Actions: Push Toward PQC](https://media.defense.gov/2026/Dec/01/2004039413/-1/-1/0/CSA_Immediate_Actions_Push_Toward_PQC.PDF) and [Executive Order 14412, Securing the Nation Against Advanced Cryptographic Attacks](https://www.federalregister.gov/documents/2026/06/25/2026-12909/securing-the-nation-against-advanced-cryptographic-attacks), along with current NIST PQC standards and guidance. Treat these as technical inputs to the project review, not as a claim that Journal is subject to federal requirements.

Inventory and assess each cryptographic use, including Ed25519 signatures, BLAKE3 hashing and key derivation, BIP39 seed handling, and iroh's QUIC/TLS transport security. Check algorithm identifiers and versioning, signed historical data, device and root key rotation, network key establishment, and the implications of future end-to-end encryption. Evaluate standardized PQC or hybrid options for security, interoperability, wire and storage size, performance, and a safe migration path for existing journals.

Done when:

- The inventory and assessment are documented, with risks and recommendations for each use.
- The review concludes whether changes are needed; if so, it includes a migration plan that preserves verification of existing data and avoids downgrade or algorithm-confusion risks.
- Required design or implementation follow-up is added to the plan with compatibility tests and updated test vectors identified.
