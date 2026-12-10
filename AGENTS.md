# CLAUDE.md

Read this first. Follow it every session.

## What this is

A forum app with no server. Each forum is a "journal": a file of signed posts that people sync with each other.

- **SPEC.md** is the design. Look things up there.
- **PLAN.md** is the build order. Work on one step at a time.

## Ground rules

- Do not change the design in SPEC.md on your own. If the spec is unclear or seems wrong, stop and ask.
- Do one PLAN.md step at a time. Finish it, test it, then stop and report.
- Keep changes small. One idea per change.
- Ask before adding any new dependency.

## How to write text

This covers comments, docs, README, commit messages, error messages, and UI text.

- Short. Polite. Plain words.
- Write for a 5th grader. Short sentences. No jargon when a simple word works.
- Most code needs no comment. When one helps, say *why*, not *what*. A few lines is fine when the why needs it; keep each line short and plain.
- No big README files. A few lines on what it is and how to run it.
- Commit messages: one short line. Example: `Add post validation`.

## How to write code

The readers are people testing the code and simpler AI agents. Make it easy for them.

- Simple beats clever. Plain loops and `match` are fine.
- Small functions. Each does one thing.
- Clear names. `validate_post`, not `vp` or `process`.
- Avoid fancy generics, traits, and macros unless there is no simple way.
- No `unsafe`. Every crate has `#![forbid(unsafe_code)]`.
- No `unwrap()` or `expect()` outside tests. Return errors.
- Errors are plain enums with short messages.
- Keep files short. Split a file when it gets long.

## Security rules (always)

See SPEC.md §15 for detail.

- Treat every peer as an attacker, even members.
- Never run or open anything that came from the network. Data only.
- Check size before reading anything from the network.
- Validate every entry before saving or showing it.
- SQL: parameters only. Never build SQL from text.
- Never open a database file that came from someone else.
- Markdown: raw HTML off, then sanitize. Links open only after a click and confirmation.
- Images load on open only when both the journal and reader allow it. Limit concurrent checks and cancel them when the post closes.

## Tests

- Every feature gets tests in the same change.
- Validation must give the same answer no matter what order entries arrive in. Test with shuffled order.
- Use small fixed test files ("test vectors") for encoding and hashing.

## Versions and changelog

- If a change is something people would notice, add a short line under
  "## Unreleased" in CHANGELOG.md.
- Don't change the version in Cargo.toml. That only happens when we make
  a release.
- To release: rename "Unreleased" to the new number, set it in
  Cargo.toml, then tag it like v0.2.0. Before 1.0, raise the middle
  number if peers must update to agree; otherwise raise the last one.

## Commands

Run all of these before saying a step is done:

```
cargo fmt --all
cargo clippy --all-targets -- -D warnings
cargo test --all
cargo deny check
```

## Layout

```
crates/
  core/     types, encoding, hashing, signing, validation (no I/O)
  store/    journal file, body store, SQLite index
  sync/     iroh networking, reconciliation, gossip
  daemon/   sync process (store + sync), talks to the app
  cli/      command-line tool for testing
  app/      desktop app (Tauri)
  web/      web gateway
fuzz/       fuzz tests for parsers
tests/      test vectors and end-to-end tests
```

`core` must not do any I/O. That keeps it easy to test.

## License

Code: Apache-2.0. SPEC.md: CC-BY-4.0.
