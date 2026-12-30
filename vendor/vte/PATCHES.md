# Relay's VTE patch

This directory contains the Rust source of the published **vte 0.15.0** crate
from the Cargo registry, upstream revision
`3b3da71c34cc1256c7e20981cf03f8eb95e08ffc` (Alacritty/VTE).
It is distributed under the original MIT or Apache-2.0 license; both license
texts are included. The original registry package checksum is
`a5924018406ce0063cd67f8e008104968b74b563ee1b85dde3ed1f7cb87d3dbd`.

The local change in `src/ansi.rs` is limited to synchronized-update buffer
allocation and its tests:

- Start with an empty allocation instead of eagerly reserving 2 MiB.
- Grow geometrically only when buffered bytes arrive, bounded by the existing
  2 MiB update limit.
- Retain at most 64 KiB of capacity after a completed update for reuse; release
  larger allocations. A chained update retains its unprocessed bytes.
- Keep the original timeout, data processing, and update-size rules unchanged.

Relay's additional allocation tests are in `tests/unit/vte_sync.rs` at the
repository root. The dependency is excluded from the workspace's formatting
and Clippy targets so unrelated upstream code is not reformatted. The root
Cargo patch builds the exact local source on every platform without a network
checkout. Remove the patch and this directory once an equivalent upstream
release is adopted and the tests have been migrated or confirmed upstream.

Run the original parser tests and Relay's added regressions from the repository
root with `cargo test --locked -p vte --lib`.
