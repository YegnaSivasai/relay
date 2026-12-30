# Relay's portable-pty patch

This directory contains the source of the published **portable-pty 0.9.0** crate
from the Cargo registry, upstream revision `f8921727a11b9f8b073e8c24821d72fd41283500`
(WezTerm), under the included MIT license. The original registry checksum is
`b4a596a2b3d2752d94f51fac2d4a96737b8705dddd311a32b9af47211f08671e`.

The change in `src/win/conpty.rs` adds `ConPtySystem::openpty_with_output`, which
takes ownership of a synchronous output handle supplied by Relay. Relay can
open the other end for overlapped reads while using the existing pseudoconsole,
shell launch, resize, and process handling code. The standard `openpty` still
creates its own output pipe. The crate is excluded from the workspace's
formatting and Clippy targets to keep the upstream source intact.

The vendored package includes the library source and upstream license. The
manifest omits the upstream example targets and their dev dependencies.
