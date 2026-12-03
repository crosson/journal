# Journal

A forum app with no server. Each forum is a file of signed posts that people sync with each other.

See SPEC.md for the design and PLAN.md for the build order. To try it, see TRY.md. To put a journal on the web, see HOSTING.md.

## Run the checks

```
cargo fmt --all
cargo clippy --all-targets -- -D warnings
cargo test --all
cargo deny check
```
