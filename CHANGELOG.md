# Changelog

Newest first. Each release has a few highlights, then the smaller
changes. Keep each line short. New lines go under an
"## Unreleased" heading at the top; add it if it is missing.

## Unreleased

- Windows: other programs can read a journal file while it is open.

## 0.1.0

The first release. It is for testing, not real use yet.

### Highlights

- Desktop app for Linux and Windows: join journals, post, comment,
  star, moderate, invite, and fork.
- Images in posts. Links are checked before they are added. Readers
  load each image with a click, or turn on auto-show.
- Web gateway, `journal-web`: read journals in a browser, and sign up,
  join, or post if the journal allows.
- Sync over the network, or by passing a file around.
- Color themes: Dark, Light, and Nord.

### Also new

- `journal`, a command-line tool for testing.
- Bring an identity made on a website into the app.
- Block peers that misbehave or flood. Set network limits in the
  Advanced drawer.
- Catching up on a big journal is fast, and seeds get far fewer syncs.
- Sort comments.
- See the version with `--version`, or in the Advanced drawer.
