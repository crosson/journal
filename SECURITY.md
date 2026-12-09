# Security

## Reporting a problem

Please report security problems privately. On GitHub, open this repo's
**Security** tab and choose **Report a vulnerability**. Please don't open a
public issue for a security problem.

## How each rule is kept

SPEC.md §15 lists the security rules. This table says where the code keeps
each one and which test proves it. Paths are under `crates/` unless they
start with `.github/`, `fuzz/` or `tests/`.

### §15.1 Every peer is treated as an attacker

| Rule | Code | Tests |
|---|---|---|
| Every receiver checks every rule itself | `core/src/journal/` (checker, settle) | `core/tests/journal_*.rs`; all use `assert_same_in_any_order` (same verdict in any arrival order) |
| A peer that breaks the protocol is dropped | `sync/src/session/` | `sync/tests/session_misbehave.rs` (forged entry, unasked data, wrong log, too long, out of order, too many refused) |
| Repeat offenders are blocked longer, in every journal | `sync/src/blocks.rs`, `sync/src/net.rs` | `blocks.rs`: `each_block_lasts_longer_up_to_a_day`, `one_bad_moment_is_one_strike`; `sync/tests/net.rs`: `a_node_that_sends_us_junk_is_blocked` |
| Our own mistakes and honest refusals never count as a strike | `net.rs` `misbehaved()` | `net.rs`: `only_the_peer_breaking_rules_is_a_strike` |

### §15.2 Data only: nothing runs

| Rule | Code | Tests |
|---|---|---|
| No code, media, or updates travel in a journal | `core/src/journal/` (typed entries only) | `core/tests/entry.rs`: `unknown_envelope_field_is_refused`, `body_content_must_be_a_map` |
| Nothing loads by itself: images become links | `daemon/src/markdown.rs` | `daemon/tests/markdown.rs`: `images_become_links_and_never_load`, `other_links_are_only_text` |
| Links open only on click, after showing the real domain, in punycode | `app/src/links.rs`, `app/ui/links.js` | `links.rs`: `only_web_links_pass`, `lookalike_domains_show_in_punycode`; `daemon/tests/markdown.rs`: `web_links_show_their_real_domain` |
| Words are rendered fresh each time, never stored as HTML | `daemon/src/markdown.rs` (called on each read) | Nothing in `store/` keeps HTML |

### §15.3 Hardening

**Parsing**

| Rule | Code | Tests |
|---|---|---|
| Size checked before reading | `core/src/cbor/decode.rs`, `sync/src/wire/` | `core/tests/cbor.rs`: `oversized_input_is_refused_unread`; `sync/tests/wire.rs`: `frame_lengths_are_checked_before_reading` |
| Non-canonical CBOR refused | `core/src/cbor/` | `core/tests/cbor.rs`: `bad_vectors_are_refused`; `core/tests/entry.rs`: `non_canonical_envelope_is_refused_even_when_signed`; `sync/tests/wire.rs`: `encodings_that_are_not_canonical_are_refused` |
| Depth limit (16) | `core/src/cbor/decode.rs` | `tests/vectors/cbor_good.txt` and `cbor_bad.txt` |
| Every list on the wire has a cap, checked on send and receive | `sync/src/wire/caps.rs` | `sync/tests/wire.rs`: `bad_messages_are_refused`, `we_never_send_what_a_peer_must_refuse` |
| Unpacked bodies have a size cap (zip bombs) | `store/src/body_store.rs` | `store/tests/body_store.rs`: `a_zip_bomb_is_not_unpacked` |
| At most 16 parents | `core/src/limits.rs` `MAX_PARENTS` | `core/tests/entry.rs`: `envelope_rules` |
| Bounded pending buffer | `store/src/journal_store/mod.rs` `drop_extra_orphans` | `store/tests/journal_batch.rs`: `a_full_pending_file_drops_the_newest_orphans` |
| Bounded reconcile rounds (64) | `sync/src/reconcile.rs` `MAX_ROUNDS` | `sync/tests/reconcile.rs`: `a_peer_cannot_keep_us_going_forever`, `a_peer_cannot_keep_the_initiator_going_forever` |
| Bounded sessions: 256 at once, 64 per node (can be raised) | `sync/src/gate.rs`, `sync/src/limits.rs`, `daemon/src/network_limits.rs` | `sync/tests/net.rs`: `one_node_cannot_take_every_session`; `network_limits.rs` tests |
| A link uses at most 8 peers; extra ones are left out | `daemon/src/links.rs` `MAX_LINK_PEERS` | `links_name_a_few_peers_at_most`; `fuzz/fuzz_targets/links.rs` |
| One strict hex reader everywhere | `core/src/hex.rs` | `core`: `reads_what_it_writes`, `refuses_every_other_form` |

**Code**

| Rule | Code | Tests |
|---|---|---|
| No `unsafe` | `#![forbid(unsafe_code)]` in every crate and fuzz target | The compiler refuses `unsafe` |
| Dependencies checked | `deny.toml`, `supply-chain/` | `.github/workflows/ci.yml`: `deny` job (cargo-deny), `audit` job (cargo audit, cargo vet) |
| Every parser fuzzed in CI | `fuzz/fuzz_targets/` (10 targets: CBOR, wire, sessions, reconcile, markdown, journal file, journal rules, links, settings, web asks) | `.github/workflows/fuzz.yml`, daily |

**Webview**

| Rule | Code | Tests |
|---|---|---|
| Markdown made safe in Rust: raw HTML off, then sanitized | `daemon/src/markdown.rs` (ammonia) | `daemon/tests/markdown.rs`: `raw_html_shows_as_text`, `only_listed_tags_and_attributes_get_through` |
| Strict CSP, no inline scripts | `app/tauri.conf.json`, `app/ui/index.html` | `app/tests/ui_rules.rs`: `the_content_security_policy_stays_strict`, `the_page_has_no_inline_scripts_styles_or_handlers` |
| HTML gets in through one helper only | `app/ui/dom.js` `setSafeHtml` | `ui_rules.rs`: `html_gets_in_only_through_the_one_helper`, `nothing_runs_text_as_code_or_html` |
| The webview never goes to a remote page | `app/src/guard.rs` | `guard.rs`: `only_app_pages_are_allowed` |
| The IPC is an allowlist | `app/build.rs`, `app/capabilities/main.json` | `ui_rules.rs`: `every_command_is_listed_allowed_and_handled` |
| The web gateway sends safety headers and a strict CSP | `web/src/` | `web/tests/pages.rs`: `every_answer_carries_the_safety_headers` |

**Storage**

| Rule | Code | Tests |
|---|---|---|
| SQL takes parameters only | `store/src/index/` | Code review; no SQL is built from text |
| SQLite: defensive mode, no extensions, untrusted schema | `store/src/index/` | `store/tests/index_open.rs`: `defensive_mode_is_on_and_trusted_schema_is_off`, `extensions_cannot_be_loaded`, `the_schema_cannot_be_written`, `triggers_never_fire` |
| Never open a database from someone else | Imports read journal files through full checks | `index_open.rs`: `an_old_file_is_replaced_not_read`, `a_garbage_file_is_replaced`; `cli/tests/sharing.rs` |

### §15.4 Limiting rogue members

| Rule | Code | Tests |
|---|---|---|
| Roles cap the damage: mods hide, only admins prune and remove | `core/src/journal/` | `core/tests/journal_roles.rs`: `a_mod_cannot_prune`, `only_admins_grant_and_only_to_members`; `journal_hide_prune.rs`: `only_mods_hide_and_only_admins_prune` |
| Seed keys only sync | `core/src/identity/` | `core/tests/identity_permission.rs`: `seed_cert_only_syncs` |
| Web keys can't moderate and don't last long (30 days) | `core/src/identity/`, `daemon/src/pairing.rs` | `core/tests/journal_devices.rs`: `a_web_key_cannot_moderate`; `identity_facts.rs`: `web_cert_with_moderate_anywhere_is_refused`; `daemon/tests/pairing.rs`: `a_paired_browser_may_post_here_only_for_30_days` |
| A device that signs two entries as the same step is caught | `core/src/journal/chain.rs` | `core/tests/journal_chains.rs` |
| A broken body is kept as proof and sent on only as a proof | `core/src/journal/bodies.rs`, `sync/src/session/serve.rs`, `fetch.rs` | `core/tests/journal_bodies.rs`; `sync/tests/session_proofs.rs` (travels as proof, false or forged proof drops the peer, too many unasked proofs, shared bodies, deleted posts) |
| A broken body sent plainly ends the sync, but is no strike: the sender may not have been able to judge it yet | `sync/src/session/fetch.rs` `check_plain_bodies` | `session_proofs.rs`: `a_bad_body_sent_plainly_ends_the_sync`; `net.rs`: `only_the_peer_breaking_rules_is_a_strike` |
| Mods are shown both kinds of proof | `daemon/src/notices.rs`, `app/ui/noticepage.js` | `daemon/tests/notices.rs`: `mods_hear_of_proofs_against_a_device` |
| Block a node by hand, saved | `daemon/src/blocked_nodes.rs`, `app/src/blocking.rs` | `blocked_nodes.rs` tests; `daemon/tests/follow.rs`: `a_node_blocked_by_hand_is_not_used`, `a_bare_node_knows_your_blocks` |

### §15.5 Out of scope

Spam, harassment and phishing links that follow the rules are for mods to
handle. Showing the real domain before a link opens (above) helps.

## Known gaps

- **Sync runs inside the app.** §15.3 asks for a separate low-privilege
  sync process. This is not built yet (PLAN.md, TODO later).
- **Web key life.** The 30-day limit on web keys is set by our pairing code.
  The protocol itself takes any expiry date.
