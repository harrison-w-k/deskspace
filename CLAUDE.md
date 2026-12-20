# DeskSpace: working notes for Claude

## Finding code
- Ask the graph first: `graphify query "<question>"` (or `graphify explain "<symbol>"`). It reads
  `graphify-out/graph.json`, built from the code alone, and answers where things are and what calls what.
- After changing code run `graphify update .` (code only, no model, a few seconds) so the graph stays current.
- Crates: `core` (config, layout, placement), `widgets` (drawing), `app` (background app), `settings` (egui window).

## Style
- Never run `cargo fmt`; the code has its own wide style.
- Plain words in comments and UI text. Config structs are `#[serde(default)]`; add fields with defaults.

## Building fast
- Release builds go to `target/next` (the installed exes in `target/release` are locked while running):
  `CARGO_TARGET_DIR=target/next cargo build --release`. Keep `target/next`: deleting it makes the next build start
  from scratch (about 10 minutes instead of 1-2).
- Checks: `cargo test -p <crate>` for the crate touched; the whole workspace only before committing.
- Widget pictures: `DESKSPACE_OUT=<folder> DESKSPACE_CONFIG='<json>' cargo test -p deskspace-widgets tests::sheet -- --ignored`
  (`DESKSPACE_CONFIG` is the JSON itself). Settings pages: `DESKSPACE_SHOT=<folder> target/next/release/deskspace-settings.exe`.
- A small change needs one picture of what changed, not every sheet.
