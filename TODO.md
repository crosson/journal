# To do later

Ideas for a later release. Not part of the PLAN.md steps.

## Secrets in memory

- Done: the seed, keys, passphrases, and the copies made on the way are
  wiped when dropped (`zeroize`). Still not wiped: the 24 words while the
  app's page shows them (browser memory), and any copy Rust makes when it
  moves a value. Both are best effort; a seed in memory is only as safe
  as the computer.

## Disk

- Done: deleted and pruned words leave no trace in the journal folder's
  files (index, its WAL, body store, journal file); a test scans every
  file for them. Pruned words you wrote stay in `kept/`, as proof (SPEC
  §9.5). Still possible: the file system or an SSD keeps old blocks until
  they are reused. No program can promise more; full-disk encryption is
  the answer there, and users choose that themselves.

## Try it by hand (done)

- Done: the app synced between two machines on the same network, and
  after time offline (the peer back-off fix came out of this).

## Desktop app

- Lookalike warnings (SPEC §5.4, PLAN step 8 "done when") are put off.
  Petnames do most of the work. Ideas when we come back: bigger sigils
  with more colors (7×7 and more colors is about 30 bits, up from 19, so
  a fake is much harder to make; this changes SPEC §4.7 and every sigil),
  or warnings only for nicknames once they exist (hand-made confusables
  table, no new crate).
