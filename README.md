# Journal

Journal is a peer-to-peer forum with no central server. Each forum, called a
**journal**, is a collection of signed entries stored on its members' devices.
Members can sync directly over a network or exchange journal exports as files.
An always-on peer can help others find and sync a journal, but it does not own
the data or control membership.

The project is under active development. The Rust core, local storage, CLI
client, iroh networking, and live journal updates are implemented. The CLI
supports creating and joining journals, managing content and moderation,
file-based sharing, and network sync. The `journal-app` crate is present, but
its current binary is only a stub; there is no graphical or browser client in
this checkout. The CLI is a testing client: it stores its seed phrase
unencrypted and is not intended for real-world use.

## Why Journal?

- **Communities choose their own rules.** There are no upvotes or downvotes.
  Members can star posts, while each journal's moderators handle abuse and
  make moderation actions visible with reasons. We move away from
  upvote/downvote mechanics which only encourage echo chambering and
  discourage healthy discourse. Instead we leave it up to the Journal's
  community to decide what each Journal's rules are.
- **No algorithmic feed.** You choose which journals to join. Posts are shown
  in a plain, explainable order. Journal is not trying to keep you hooked
  or addicted to a platform.
- **No central host or owner** Journals are identified by cryptographic IDs,
  not globally reserved names. Communities can fork a journal and continue
  with its history under different management.
- **Offline friendly.** Entries can be created locally and synced later, or
  shared by exporting and importing files.

## Project status

| Part | Status |
|---|---|
| Rust core: signed entries, identities, journal rules and validation | Implemented |
| Local journal files, body store and rebuildable SQLite index | Implemented |
| `journal` CLI client: create/join, post/comment/edit/delete, search, stars, invites and moderation | Implemented as a testing client |
| File export/import for offline sharing | Implemented |
| iroh QUIC sessions, journal join, one-shot sync, LAN and Internet modes | Implemented |
| Live updates | Implemented: public journals gossip entry announcements; private journals use periodic sync without gossip |
| `journal-app` graphical client | Stub only in this checkout |
| Web client / web gateway | Not implemented |

The detailed protocol and security design is in [SPEC.md](SPEC.md). The
planned implementation order is in [PLAN.md](PLAN.md).

## Install the testing CLI

Install [Rust 1.100](rust-toolchain.toml) or newer, then install the CLI from
the repository root:

```sh
cargo install --path crates/cli
journal help
```

The `journal` executable is placed in `~/.cargo/bin`. Make sure that directory
is on your `PATH`.

## Quick demo

This short example creates a journal and a post. `init` prints a 24-word seed
phrase; this CLI stores it unencrypted under `~/.journal`, so use a throwaway
home for trying it out:

```sh
journal --home /tmp/journal-demo init
journal --home /tmp/journal-demo create RC
journal --home /tmp/journal-demo RC topics
journal --home /tmp/journal-demo RC post General "First build" --text "Hello, journal!"
journal --home /tmp/journal-demo RC list
```

For the full walkthrough—including inviting a second identity, file-based
sharing, moderation, and LAN or internet sync—see [TRY.md](TRY.md). When
finished, remove the temporary data with `rm -rf /tmp/journal-demo`.

## How sharing works

Each journal has a local append-only record of signed entries. The SQLite
index is derived data and can be rebuilt. Network connections use iroh QUIC
and the `jrnl/1` protocol. Sync reconciles entry IDs, then requests the
envelopes, bodies, and identity logs it needs; received data is validated
locally. Peers do not exchange database files.

When `journal serve` is running, it serves the local journals and keeps them
up to date with known peers. Public journals announce new entry IDs over an
iroh-gossip topic. Gossip carries announcements, not journal contents: peers
then open a regular sync session to fetch and validate missing entries.
Periodic re-sync fills gaps when an announcement is missed. Private journals
do not join gossip topics; they use periodic sync instead. See [TRY.md](TRY.md)
for LAN and Internet walkthroughs.

For offline sharing, `journal JOURNAL export DIR` writes an export folder and
`journal import DIR` reads it through the same validation path.

Never copy a whole `~/.journal` directory between machines. It contains device
keys; using the same key from two machines can create conflicting entries.
Use journal exports for file transfer instead.

For the CLI's exact commands and current limitations, run `journal help` and
read [TRY.md](TRY.md).

## Development

The repository is a Rust workspace with these crates:

- `journal-core`: identifiers, encoding, signatures, identity and journal
  validation rules.
- `journal-store`: append-only journal storage, body storage and SQLite index.
- `journal-sync`: wire format, Negentropy reconciliation, sync sessions,
  peer tracking and live update scheduling, including gossip announcements.
- `journal-daemon`: iroh endpoints, QUIC protocol routing, gossip setup and
  journal serving.
- `journal-cli`: the `journal` testing tool.
- `journal-app`: placeholder binary; the graphical client is future work.

Run the same checks used in CI:

```sh
cargo fmt --all --check
cargo clippy --all-targets -- -D warnings
cargo test --all
cargo deny check
```

## License

Apache-2.0. See the `license` field in the workspace manifest.
