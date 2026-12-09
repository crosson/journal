# Journal

Journal is a forum with no central server. Each forum, called a **journal**,
is a set of signed posts that lives on its members' own computers. Members
sync with each other over the network, or by passing files around, like on a
USB stick. A computer that is always on can help people find each other, but
it does not own the journal or decide who belongs.

## Why Journal?

- **No owner.** No company hosts or owns a journal, and no one can shut
  yours down. Every member keeps a full copy.
- **No owned names.** A journal is known by an ID made from its first entry,
  not a name someone reserves. Anyone can start their own "RC Club". No one
  owns a name, theme, or topic, so several competing journals may share a
  name.
- **No algorithm.** You pick which journals to join. Posts are sorted in
  plain ways you choose, like newest or most stars. Nothing is trying to keep
  you scrolling: no algorithm, no doom scrolling.
- **No downvotes.** Members can star posts. That's it. We think downvotes
  push people toward agreeing and away from honest talk, and they reinforce
  echo chambers. It's not the app's job to bury unwanted posts. Mods can do
  that, and journals whose mods abuse it risk losing members.
- **Communities make their own rules.** Mods handle abuse. Every mod action
  is signed, public, and needs a reason. Transparency matters: a hidden post
  is one click away, and you can see why it was hidden.
- **Forking a journal.** You can always leave and take the forum with you.
  If a community dislikes how a journal is run, anyone in it can fork it:
  keep the members and history, and carry on under new admins. People move
  to the fork and pick up where they left off, under new mods.
- **Works offline.** Write posts with no connection. They sync later.
- **Simple Markdown.** No fussy WYSIWYG editors, just plain Markdown.

![Example](./app_showcase.png)

## Installation

There are no downloads yet, so for now you build from source. Both the app
and the CLI are for testing, not real use yet. You need
[Rust](https://rustup.rs) 1.100 or newer.

### The desktop app

On Linux, the app needs a few system libraries first. On Debian or Ubuntu:

```sh
sudo apt-get install libwebkit2gtk-4.1-dev libgtk-3-dev librsvg2-dev libsoup-3.0-dev
cargo build -p journal-app --release
```

For Windows, GitHub Actions builds `journal-app.exe`; see TRY.md part 5.

The app seals your 24 words with a passphrase. It keeps its data in
`~/.journal`, like the CLI. Set `JOURNAL_HOME` to use another folder. Close
the app before using the CLI on the same folder.

### Set up the CLI

From the repo folder:

```sh
cargo install --path crates/cli
journal help
```

This puts `journal` in `~/.cargo/bin`. Make sure that folder is on your
`PATH`.

The CLI keeps your 24 words **unencrypted** in `~/.journal`. When trying it
out, use `--home` to keep everything in a throwaway folder.

### A demo journal

To see the app with something in it, make a demo journal: a month of
made-up posts, comments, and stars by a few made-up people. Use a fresh
folder, so it stays apart from your own data:

```sh
journal --home /tmp/demo init
journal --home /tmp/demo demo
JOURNAL_HOME=/tmp/demo cargo run -p journal-app
```

The app opens the journal. A note at the top says your 24 words have no
passphrase; *Lock it* adds one, but for a demo you can skip it. You are the
journal's admin, so you can try the mod tools too. The made-up people's keys
are thrown away, so they never post again.

Clean up with `rm -rf /tmp/demo`.

[TRY.md](TRY.md) goes further: two people sharing a journal, moderation,
two machines, and syncing over the network. A test runs its CLI
steps, so they stay correct. `journal help` lists every command.

### Web gateway

The web gateway is a work in progress. It shows a journal as a normal
website, so people can read it in a browser without the app. You can even
run a few ads on it. People can still use the app with the same journal.
See [HOSTING.md](HOSTING.md) to run one.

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
- The desktop app syncs only while it is open, like a book you open to
  read. When you close it, nothing keeps running.

**Never copy your `~/.journal` folder to another machine.** It holds your
device keys. If two machines post with the same key, their posts clash and
are thrown out. Use `export` and `import` instead. And protect your 24
words with a passphrase.

## For reviewers

- [SPEC.md](SPEC.md) is the design. [PLAN.md](PLAN.md) is the build order.
  [CLAUDE.md](CLAUDE.md) has the code rules and folder layout.
- All the rules live in `crates/core`, which does no I/O. Start there.
- Security rules are in SPEC.md §15. In short: treat every peer as an
  attacker, never run anything from the network, and check every entry.

Run the checks CI runs. They build the desktop app too, so install the Linux
libraries above first:

```sh
cargo fmt --all --check
cargo clippy --all-targets -- -D warnings
cargo test --all
cargo deny check
```

## License

The code is under the Apache License 2.0 (see [LICENSE](LICENSE)).
SPEC.md is under CC-BY-4.0.
