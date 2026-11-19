# Try it

A short walk through the `journal` testing tool. It has no network yet: people
share a journal by copying a folder, like on a USB stick.

`crates/cli/tests/try_md.rs` runs these same steps, so they stay true.

## 1. Build

```
cargo build --release -p journal-cli
J=$PWD/target/release/journal
```

## 2. One machine, two people

`--home` gives each person their own folder, so Alice and Bob can share one machine.

```
A="$J --home /tmp/alice"
B="$J --home /tmp/bob"
$A init
$B init
```

Each `init` shows 24 words. In real use you would write them down.

Alice founds a forum and posts. Each command prints an ID; we keep it in a variable.

```
$A journal create RC
$A topics RC
POST=$($A post RC General "My quad build" --text "Frame: 5 inch" | awk '{print $2}')
$A list RC
```

Alice invites Bob and writes the forum to a folder (the "USB stick").

```
LINK=$($A invite RC | tail -1)
$A export RC /tmp/usb
```

Bob joins with the link and the folder, comments, and writes his copy back.

```
$B join "$LINK" /tmp/usb
COMMENT=$($B comment RC $POST --text "Nice build!" | awk '{print $2}')
$B export RC /tmp/usb
```

Alice takes in Bob's copy. Bob is new, so his comment waits for a mod.

```
$A import /tmp/usb
$A show RC $POST
$A members RC
$A approve RC $COMMENT
$A show RC $POST
```

Alice moderates. Every mod action is public, with a reason.

```
$A hide RC $COMMENT --reason off_topic
$A show RC $POST
$A show RC $POST --reveal
$A unhide RC $COMMENT
$A modlog RC
```

Bob gets Alice's copy and sees the same forum.

```
$A export RC /tmp/usb
$B import /tmp/usb
$B show RC $POST
$B search RC "quad build"
```

More to try: `edit`, `delete`, `star`, `pin`, `lock`, `prune`, `grant-mod`.
`$J help` lists everything.

Clean up:

```
rm -rf /tmp/alice /tmp/bob /tmp/usb
```

## 3. Two machines

Same steps, but Alice and Bob each use their own machine, and you carry the
folder between them (a USB stick, `scp`, or `rsync`).

- Run `journal init` on **each** machine, so each gets its own seed and keys.
- Copy only the **export folder** (`/tmp/usb` above), never `~/.journal`. That
  folder holds your device keys. If two machines post with the same key, their
  entries clash and both are thrown out.
- After each change, export, copy the folder over, and `import` (or `join` the
  first time) on the other machine.

## Know the limits

This is a testing tool. It keeps your seed **unencrypted** in `~/.journal/seed`
(or `DIR/seed` with `--home`). Don't use it for anything real.
