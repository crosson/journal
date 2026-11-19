# Try it

A short walk through the `journal` testing tool. It has no network yet: people
share a journal by copying a folder, like on a USB stick.

`crates/cli/tests/try_md.rs` runs these same steps, so they stay true.

## 1. Install

From the repo folder:

```
cargo install --path crates/cli
```

This puts the `journal` program in `~/.cargo/bin`. Check it works:

```
journal help
```

Commands inside a journal put the journal's name first, like
`journal RC list`. That way you can press the up arrow and change only the
end of the line.

Some commands print an ID or a link that a later command needs. Those are
shown like `<POST>`. Copy them from what the earlier command printed. An ID
can be shortened to its first 4 or more characters.

## 2. One machine, two people

`--home` gives each person their own folder, so Alice and Bob can share one
machine. Alice uses `/tmp/alice` and Bob uses `/tmp/bob`.

Set up both people. Each shows 24 words; in real use you would write them down.

```
journal --home /tmp/alice init
journal --home /tmp/bob init
```

### Alice founds a forum and posts

```
journal --home /tmp/alice create RC
journal --home /tmp/alice RC topics
journal --home /tmp/alice RC post General "My quad build" --text "Frame: 5 inch"
```

The post command prints something like `Posted a07b6339d9da`. That is `<POST>`.

```
journal --home /tmp/alice RC list
```

### Alice invites Bob

```
journal --home /tmp/alice RC invite
```

The last line it prints is the link, like `jrnl:0155…?invite=7f3a…`. That is
`<LINK>`. Now Alice writes the forum to a folder, our pretend USB stick:

```
journal --home /tmp/alice RC export /tmp/usb
```

### Bob joins and comments

```
journal --home /tmp/bob join "<LINK>" /tmp/usb
journal --home /tmp/bob RC comment <POST> --text "Nice build!"
```

The comment command prints something like `Commented 21df490f3e5e`. That is
`<COMMENT>`. Bob writes his copy back to the stick:

```
journal --home /tmp/bob RC export /tmp/usb
```

### Alice takes in Bob's copy

Bob is new, so his comment waits for a mod to approve it.

```
journal --home /tmp/alice import /tmp/usb
journal --home /tmp/alice RC show <POST>
journal --home /tmp/alice RC members
journal --home /tmp/alice RC approve <COMMENT>
journal --home /tmp/alice RC show <POST>
```

### Alice moderates

Every mod action is public, with a reason.

```
journal --home /tmp/alice RC hide <COMMENT> --reason off_topic
journal --home /tmp/alice RC show <POST>
journal --home /tmp/alice RC show <POST> --reveal
journal --home /tmp/alice RC unhide <COMMENT>
journal --home /tmp/alice RC modlog
```

### Bob gets Alice's copy

```
journal --home /tmp/alice RC export /tmp/usb
journal --home /tmp/bob import /tmp/usb
journal --home /tmp/bob RC show <POST>
journal --home /tmp/bob RC search "quad build"
```

More to try: `RC edit`, `RC delete`, `RC star`, `RC pin`, `RC lock`,
`RC prune`, `RC grant-mod`.
`journal help` lists everything.

### Clean up

```
rm -rf /tmp/alice /tmp/bob /tmp/usb
```

## 3. Two machines

Here Alice and Bob each have their own machine, so neither needs `--home`:
each uses `~/.journal`. You carry the export folder between them on a USB
stick or with `rsync`.

Never copy `~/.journal` itself. It holds your device keys. If two machines
post with the same key, their entries clash and both are thrown out.

### On machine 1 (Alice)

```
journal init
journal create RC
journal RC post General "Hello from machine 1" --text "First post"
journal RC invite
journal RC export /tmp/usb
```

Note the post's ID (`<POST>`) and the link that `invite` printed (`<LINK>`).
Then copy the folder to machine 2. `--delete` makes the copy match exactly, so
words someone deleted don't linger in old files:

```
rsync -a --delete /tmp/usb/ machine2:/tmp/usb/
```

### On machine 2 (Bob)

```
journal init
journal join "<LINK>" /tmp/usb
journal RC list
journal RC comment <POST> --text "Hello from machine 2"
journal RC export /tmp/usb
```

Copy the folder back to machine 1:

```
rsync -a --delete /tmp/usb/ machine1:/tmp/usb/
```

### Back on machine 1

```
journal import /tmp/usb
journal RC show <POST>
journal RC approve <COMMENT>
journal RC show <POST>
```

From here, after each change: `export`, copy the folder over, and `import` on
the other machine.

## Know the limits

This is a testing tool. It keeps your seed **unencrypted** in `~/.journal/seed`
(or `DIR/seed` with `--home`). Don't use it for anything real.
