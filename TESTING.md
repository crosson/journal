# Testing

`cargo test --all` runs the normal tests. The tests below are special:
they are slow, need other tools, or make files. Run them by hand.

## Speed and load

These build a journal with 100,000 entries, so they take a while. They
print numbers; compare them before and after a change. Run one at a time,
so the memory figures are their own. `--release` gives real numbers, but
it is a second full build in `target/`, so it takes more disk space.

- Checking a big journal:
  `cargo test --release -p journal-core --test speed -- --ignored --nocapture`
- A big journal through the store:
  `cargo test --release -p journal-store --test speed -- --ignored --nocapture`
- What one sync costs a seed:
  `cargo test --release -p journal-sync --test load -- --ignored --nocapture`
- How long sealing a seed takes:
  `cargo test -p journal-daemon --test seed_store time_a_real_seal -- --ignored --nocapture`

## Test vectors

The files in `tests/vectors` are printed by ignored tests. Only print them
again on purpose, when a format or formula changes. Each test says how to
run it at the top of the test (search for `#[ignore]`).

## Browser code

The browser's JavaScript is tested with `gjs`. Run from the repo root:

- `gjs -m tests/js/keys_test.js`
- `gjs -m tests/js/theme_test.js`

## Fuzz tests

These need nightly Rust and `cargo fuzz`. CI runs each one for three
minutes every night. To run one by hand, from `fuzz/`:

`cargo +nightly fuzz run wire corpus/wire seeds/wire -- -max_total_time=180`

Targets are listed in `fuzz/fuzz_targets`. A crash becomes a normal test.
