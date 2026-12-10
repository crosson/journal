# Changelog

A few plain lines for each release. Newest first.

## Unreleased

- Check external images before adding their links to a post or comment.
- New journals use protocol level 2. Older app versions can only read them.
- Readers may opt in to automatically show checked images when opening posts.
- Catching up on a big journal is much faster.
- Each journal re-syncs with 3 peers every 2 minutes, not all of them, so
  seeds get far fewer syncs. New posts still come in seconds.
- Pick a color theme (Dark, Light, Nord) on your page.

## 0.1.0

The first release. It is for testing, not real use yet.

- Desktop app for Linux and Windows: join journals, post, comment, star,
  moderate, invite, and fork.
- `journal`, a command-line tool for testing.
- `journal-web`, a web gateway: read journals in a browser, and sign up
  or post from it if the journal allows.
- Sync over the network, or by passing a file around.
