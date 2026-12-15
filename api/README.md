# api/ — the contract of what dpaa2ctl prints

With `--format json`, a dpaa2ctl command prints exactly one JSON document on
stdout. This tree holds the hand-written CUE schema of those documents: a
program that reads dpaa2ctl output can rely on what it defines.

## Layout

- `cue.mod/module.cue` — the CUE module, `cunabli.dev/dpaa2/api`.
- `output/` — package `output`: what a command prints under
  `--format json`.
  - `document.cue` — `#Document`, the disjunction of every document kind.
  - one file per command parent (`mc.cue`, ...), holding the kinds that
    parent's commands print. A parent gets its file with its first
    document.
- `_fixtures/` — `accept_*.json` documents must vet green against
  `#Document`; each `refuse_*.json` must fail, and its `<name>.expect`
  sidecar holds a substring the vet output must contain (a field path and
  the reason, not an error count).

## Rules

- Every document carries `kind` and `schema_version`. A list document
  carries its rows under `items`.
- A kind names the thing reported, not the command. Two commands that print
  the same thing share a kind.
- `schema_version` is one number per kind. Adding a field does not raise it.
  Removing, renaming or retyping a field raises it.
- Definitions are closed: a field the schema does not define is refused.
- Keys are snake_case and equal the option words: `--num-queues` is
  `num_queues`.
- A reading the board could not give is `null`, never zero or empty.
- Nothing is generated from the schema and nothing validates at run time.
  The schema is checked against the CLI's committed JSON test snapshots.

## Adding or changing a document kind

1. Declare the report in the command's Rust module with its kind and
   version: `show Name("kind", 1) { ... }` or `list Name("kind", 1) of Row;`.
2. Give the command a JSON snapshot test. Its snapshot is named after the
   command path: path words joined by `__`, dashes as underscores, then
   `__json.snap`, under `crates/dpaa2-cli/tests/<parent>/snapshots/`. A
   test fails for a command without one.
3. Define the kind in `output/<parent>.cue` with `kind` and
   `schema_version` as literals, and add it to `#Document` in
   `output/document.cue`.
4. For a new constraint class, add a `refuse_*.json` fixture with its
   `.expect` sidecar and bump the refuse count in
   `scripts/checks/cli-contract.sh`.
5. Run `sh scripts/checks/cli-contract.sh`: it vets the module, every JSON
   snapshot, and the fixtures. `cue` (0.17.1) is expected on PATH.
