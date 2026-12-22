# Changed copies of other projects

Crates we had to change, used in place of the original through `[patch]` in
`Cargo.toml` (ADR 0106 in the docs repository). They keep their own licence.

## `font-kit`

A copy of [`zed-industries/font-kit`](https://github.com/zed-industries/font-kit)
at commit `94b0f28166665e8fd2f53ff6d268a14955c82269`, the one GPUI asks for
(MIT or Apache-2.0), without its examples, tests and sample fonts.

**What we changed**: `Font::raster_bounds` in `src/loaders/core_text.rs`
measures a letter at the size it is drawn at. The original measures it at 16
points, where San Francisco's letters have another shape: the edges of the
letters of titles were cut off on macOS. `tests/glyph_bounds.rs` (in this
repository) checks it.

**When GPUI is updated**: look at the commit of `font-kit` it asks for. If
the original has the fix, delete this folder and the `[patch]`; otherwise
copy that commit here and make the change again.
