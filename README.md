# Journal

Journal is a forum with no central server. Each forum, called a **journal**,
is a set of signed posts that lives on its members' own computers. Members
sync with each other over the network, or by passing files around, like on a
USB stick. A computer that is always on can help people find each other, but
it does not own the journal or decide who belongs.

Journal is still being built. This page is for people who want to try it,
read the code, or question how it works.

## Why Journal?

- **No owner.** No company hosts your forum, and no one can shut it down or
  sell it. Every member keeps a full copy.
- **No owned names.** A journal is known by an ID made from its first entry,
  not a name someone reserves. Anyone can start their own "RC Club".
- **No algorithm.** You pick which journals to join. Posts are sorted in
  plain ways you choose, like newest or most stars. Nothing is trying to keep
  you scrolling.
- **No downvotes.** Members can star posts. That's it. We think downvotes
  push people toward agreeing and away from honest talk.
- **Communities make their own rules.** Mods handle abuse. Every mod action
  is signed, public, and needs a reason. Hidden posts are one click away.
- **You can always leave and take the forum with you.** If a community
  dislikes how a journal is run, it can fork it: keep the history and carry
  on under new mods.
- **Works offline.** Write posts with no connection. They sync later.

## Design choices and their costs

Every choice above costs something. We would rather say so up front. If you
think we got one wrong, please open an issue. The full reasoning is in
[SPEC.md](SPEC.md).

| Choice | What it costs | How we handle it |
|---|---|---|
| No server; every member keeps a copy | Each member stores the whole journal | Journals stay small. Big ones archive and start a new volume with recent history (SPEC §7.2). |
| No owned names | Someone can make a lookalike journal | Each journal and person has a picture made from its ID (a "sigil"), and you can give people your own nicknames (SPEC §4.7, §5.4). |
| No downvotes, no ranking | Less signal about bad posts | Mods hide and remove posts in the open. New members start on probation (SPEC §6.4). |
| Mods have real power | A bad mod can still hide things | The mod log is public, and forking is cheap (SPEC §6.3, §7.1). |
| Deleting is a request, not a guarantee | Someone may have kept a copy before you deleted | Honest members' copies drop the words. No peer-to-peer system can force a stranger to forget (SPEC §9.5). |
| No account recovery | Lose your 24 words and your identity is gone | Write them down. Recovery through friends was turned down because it is easy to abuse (SPEC §16). |
| Private journals are members-only, not end-to-end encrypted (yet) | Members' computers hold the plain text | Only members can fetch anything. Encrypted journals are planned for later (SPEC §6.7, §16). |
| Peers connect directly | Peers can see your IP address | Use a VPN or Tor if that matters to you (SPEC §4.9). |

## Project status

"CLI" is the `journal` command-line tool. It is for testing, not real use.

| Part | Status | In the CLI |
|---|---|---|
| Identities: 24-word seed, device keys | Done | Yes |
| Journals: create, topics, invites, join | Done | Yes |
| Posts, comments, edits, deletes, stars, search | Done | Yes |
| Moderation: approve, hide, prune, pin, lock, mod log | Done | Yes |
| Roles and admin votes | Done | Only `grant-mod` |
| Public and private journals | Done | Yes |
| Saving to disk, with a search index that can be rebuilt | Done | Yes |
| Sharing by files (export and import) | Done | Yes |
| Syncing over the network, on a LAN or the internet | Done | Yes |
| Live updates while running | Done | Yes (`serve`) |
| Forks and archives | In development | No |
| Desktop app | In development | — |
| Web client | In development (TBD) | — |
| Hardening: fuzz tests in CI, audits, post-quantum review | Planned | — |

[PLAN.md](PLAN.md) lists the build steps in order.

## Try it

### Set up

You need [Rust](https://rustup.rs) 1.100 or newer. From the repo folder:

```sh
cargo install --path crates/cli
journal help
```

This puts `journal` in `~/.cargo/bin`. Make sure that folder is on your
`PATH`.

The CLI keeps your 24 words **unencrypted** in `~/.journal`. When trying it
out, use `--home` to keep everything in a throwaway folder.

### A demo journal

Alice starts a journal and invites Bob. Both live on one computer, each with
their own `--home` folder. A folder in `/tmp/usb` stands in for a USB stick.

Some commands print an ID or link that a later command needs. Those are
shown like `<POST>`. Copy them from the earlier output.

```sh
journal --home /tmp/alice init
journal --home /tmp/bob init

# Alice makes a journal called RC and posts.
journal --home /tmp/alice create RC
journal --home /tmp/alice RC topics
journal --home /tmp/alice RC post General "My quad build" --text "Frame: 5 inch"   # prints <POST>
journal --home /tmp/alice RC invite                                               # last line is <LINK>
journal --home /tmp/alice RC export /tmp/usb

# Bob joins from the "USB stick" and comments.
journal --home /tmp/bob join "<LINK>" /tmp/usb
journal --home /tmp/bob RC comment <POST> --text "Nice build!"                     # prints <COMMENT>
journal --home /tmp/bob RC export /tmp/usb

# Bob is new, so Alice approves his comment.
journal --home /tmp/alice import /tmp/usb
journal --home /tmp/alice RC approve <COMMENT>
journal --home /tmp/alice RC show <POST>
```

Clean up with `rm -rf /tmp/alice /tmp/bob /tmp/usb`.

[TRY.md](TRY.md) goes further: moderation, two machines, and syncing over the
network. A test runs its steps, so they stay correct.

## How it works

- Each post, comment, and mod action is an **entry**, signed by the person
  who made it.
- A journal is a file of entries that only grows. A search index sits beside
  it, and can be thrown away and rebuilt from the file.
- When two members sync, they work out which entries each one is missing and
  send only those. Every entry is checked against the journal's rules before
  it is saved. Peers never send each other database files.
- Every copy applies the same rules. Two members with the same entries see
  the same forum, no matter what order the entries arrived in.
- On a network, peers connect by public key using [iroh](https://iroh.computer).
  It works on a LAN or across the internet.

**Never copy your `~/.journal` folder to another machine.** It holds your
device keys. If two machines post with the same key, their posts clash and
are thrown out. Use `export` and `import` instead.

## For reviewers

- [SPEC.md](SPEC.md) is the design. [PLAN.md](PLAN.md) is the build order.
  [CLAUDE.md](CLAUDE.md) has the code rules and folder layout.
- All the rules live in `crates/core`, which does no I/O. Start there.
- Security rules are in SPEC.md §15. In short: treat every peer as an
  attacker, never run anything from the network, and check every entry.

Run the checks CI runs:

```sh
cargo fmt --all --check
cargo clippy --all-targets -- -D warnings
cargo test --all
cargo deny check
```

## License

Not chosen yet.
