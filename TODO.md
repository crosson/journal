# To do later

Ideas for a later release. Not part of the PLAN.md steps.

## CLI

- `journals` shows your role in each journal (member, on probation, mod,
  admin, or not in it yet).
- `JOURNAL leave`: sign a leave entry if the spec has one (check SPEC §6), then
  delete the journal from this machine.
- `JOURNAL delete-local` (or `leave --keep-membership`): delete the journal
  from this machine only: its folder, its identity in `me/`, and that
  identity's log. Warn that the device key is gone for good.
- `serve` prints one line per sync, like `synced Club with 2276a3…: 2 new entries`.

## Secrets in memory

- Wipe the seed and root keys from memory when done with them. `Seed` and
  `SecretKey` don't wipe themselves yet (no `zeroize`), so an unlocked seed
  stays in freed memory until it's reused. Needs a dependency OK.

## Disk

- Make sure deleted and pruned words (SPEC §9.5) are really gone from disk.
  Check the SQLite index (free pages, the WAL, `secure_delete`), the body
  store, and `journal.jrnl`.

## Try it by hand (once the desktop app is built)

- Sync the app between two machines (the user has one Linux desktop for
  now). Plan: after step 8, make a Windows build, then test sync between
  Linux and Windows, both live and after time offline.

- Fork a journal on one machine and join the fork from the second, as an
  old member (`JOURNAL link`) and as a newcomer (`JOURNAL invite`). Add a
  fork section to TRY.md for this.

## Desktop app

- Show a loading screen while the app starts. Opening takes about 5
  seconds, and a blank window may leave people wondering what is happening.
  First find where the time goes (opening the journal and building its
  index, or the window itself), then show a quiet "Opening Demo…" with the
  journal's sigil until the first draw.
- Lookalike warnings (SPEC §5.4, PLAN step 8 "done when") are put off.
  Petnames do most of the work. Ideas when we come back: bigger sigils
  with more colors (7×7 and more colors is about 30 bits, up from 19, so
  a fake is much harder to make; this changes SPEC §4.7 and every sigil),
  or warnings only for nicknames once they exist (hand-made confusables
  table, no new crate).
