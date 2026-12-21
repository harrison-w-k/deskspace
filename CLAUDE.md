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

## graphify

This project has a knowledge graph at graphify-out/ with god nodes, community structure, and cross-file relationships.

Rules:
- When graphify-out/graph.json exists, use the graph before your first grep, search or source-file read for a codebase question, and put this rule in every subagent prompt that explores code. For a precise structural lookup, run a terse `file:line` command — `graphify def NAME`, `graphify callers NAME` / `graphify callees NAME` (add `--depth 3` for callers of callers), `graphify chain FROM TO`, `graphify importers FILE`, `graphify tests NAME`, or `graphify outline FILE`; `callers` already cross-checks with rg, so do not grep again to confirm. Use `graphify query "<question>"` for a broad question about how a feature spans files. Read raw files only for the lines these commands point to. Use `graphify path "<A>" "<B>"` for relationships and `graphify explain "<concept>"` for focused concepts. When the answer is under a Markdown heading, `graphify section "<heading>"` prints that section's text, so the .md need not be opened. These return a scoped subgraph, usually much smaller than GRAPH_REPORT.md or raw grep output.
- If graphify-out/wiki/index.md exists, use it for broad navigation instead of raw source browsing.
- Read graphify-out/GRAPH_REPORT.md only for broad architecture review or when query/path/explain do not surface enough context.
- After modifying code, run `graphify update .` to keep the graph current (AST-only, no API cost).
- A committed graphify-out/graph.json is rewritten whole on every build, so a large diff to it in a pull request is expected. Do not flag it as churn or suggest skipping the graph rebuild or its hooks.
