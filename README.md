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
  dislikes how a journal is run, anyone in it can fork it: keep the members
  and history, and carry on under new admins.
- **Works offline.** Write posts with no connection. They sync later.

## Design choices and their costs

Every choice above costs something. We would rather say so up front. If you
think we got one wrong, please open an issue. The full reasoning is in
[SPEC.md](SPEC.md).

| Choice | What it costs | How we handle it |
|---|---|---|
| No server; every member keeps a copy | Each member stores the whole journal | Journals stay small. Big ones archive and start a new volume with recent history (SPEC §7.2). |
| No owned names | Someone can make a lookalike journal | Each journal and person has a picture made from its ID (a "sigil"). Your app remembers the names you trust, called petnames (SPEC §4.7, §5.4). |
| No directory, and forks are never listed | Journals, and forks of them, are harder to find | A journal spreads when people share its link: in a post, a blog, a flyer (SPEC §5.4, §7.4). |
| No downvotes, no ranking | Less signal about bad posts | Mods hide and remove posts in the open. New members start on probation (SPEC §6.4). |
| Mods have real power | A bad mod can still hide things | The mod log is public, and anyone can fork. A fork starts with no mods (SPEC §6.3, §7.1). |
| Deleting is a request, not a guarantee | Someone may have kept a copy before you deleted | Honest members' copies drop the words. No peer-to-peer system can force a stranger to forget (SPEC §9.5). |
| Forks are a clean break | Deleting in one journal doesn't reach its forks | You are still a member of each fork, so you can delete there too (SPEC §7.1, §9.6). |
| An archived journal is frozen for good | Once archived, not even authors can delete | Archiving needs a majority of the admins. Until then, authors can delete anytime, or leave and take their words with them (SPEC §6.9, §7.2). |
| No account recovery | Lose your 24 words and your identity is gone | Write them down. Recovery through friends was turned down because it is easy to abuse (SPEC §16). |
| Private journals are members-only, not end-to-end encrypted (yet) | Members' computers hold the plain text | Only members can fetch anything. Encrypted journals are planned for later (SPEC §6.7, §16). |
| Peers connect directly | Peers can see your IP address | Use a VPN or Tor if that matters to you (SPEC §4.9). |

## Try it

There are two ways in: the `journal` command-line tool (the CLI), and the
desktop app. Both are for testing, not real use yet.

### Set up the CLI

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
journal --home /tmp/alice RC export /tmp/usb

# Bob takes in Alice's copy. Then he forks it: no one's say-so needed.
journal --home /tmp/bob import /tmp/usb
journal --home /tmp/bob RC fork RC2
journal --home /tmp/bob journals
journal --home /tmp/bob RC2 list
```

Clean up with `rm -rf /tmp/alice /tmp/bob /tmp/usb`.

[TRY.md](TRY.md) goes further: moderation, two machines, syncing over the
network, and the desktop app. A test runs its CLI steps, so they stay correct.
`journal help` lists every command.

### The desktop app

On Linux, the app needs a few system libraries first. On Debian or Ubuntu:

```sh
sudo apt-get install libwebkit2gtk-4.1-dev libgtk-3-dev librsvg2-dev libsoup-3.0-dev
cargo run -p journal-app
```

For Windows, GitHub Actions builds `journal-app.exe`; see TRY.md part 5.

The app seals your 24 words with a passphrase. It keeps its data in
`~/.journal`, like the CLI. Set `JOURNAL_HOME` to use another folder. Close
the app before using the CLI on the same folder.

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
- The desktop app never touches the network or the journal files itself.
  It asks a local sync process (the daemon), which does that work.

**Never copy your `~/.journal` folder to another machine.** It holds your
device keys. If two machines post with the same key, their posts clash and
are thrown out. Use `export` and `import` instead.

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

Not chosen yet.
