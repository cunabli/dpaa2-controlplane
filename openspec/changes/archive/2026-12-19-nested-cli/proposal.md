## Why

`dpaa2ctl` is a flat five-command tool that reaches only the intent path.
The families the library manages are not addressable from it, so restool is
still needed to look at one object. Its results are Rust debug output and
hand-aligned text with no machine form, its diagnostics share stdout with
the result, and its help, diagnostics and refusals cite decision records,
design decisions and tracker ids that mean nothing to an operator. The
library and the board work are complete enough that the remaining gap is
the surface between the operator and them.

This change is the first of two under epic `dpaa2-controlplane-zkxr`, whose
notes hold the grilling rulings R1–R28. It delivers the nested command
tree, the result and error contracts, and read access to every family. The
second change, `object-mutations`, adds the mutating object verbs.

## What Changes

- **BREAKING** The flat commands `scan`, `ensure`, `dry-run`, `status` and
  `wait-ready` are removed with no aliases. Every command lives under one
  of four parents (ADR-0029):
  - `intent check | plan | apply | status` — the porcelain.
  - `object <family> list | show` — the plumbing, read verbs only in this
    change.
  - `mc version | objects | capacity | backend | wait-ready`.
  - `systemd service plan | apply` — the host half, composed over intent.
- **BREAKING** `intent apply` converges the board only. Link files, the
  udev reload and the interface renames move to `systemd service apply`,
  which runs the same convergence first. The provisioning unit runs
  `systemd service apply`.
- **BREAKING** `intent status` judges the board against the intent only and
  loses `--detail`; per-object detail moves to `object <family> show`.
- **BREAKING** Options are renamed: the global `--container` becomes
  `--root`, `--southbound ledger|restool` becomes `--backend auto|restool`,
  and `--no-link`/`--link-dir` leave the intent path.
- New global options: `--format table|json`, `--color auto|always|never`,
  `-v`/`-q`, `--trace <FILE>`, `--explain <CODE>`. The global
  `--config <CONFIG>` stays the one configuration file option, and the
  `intent` commands read the intent from it.
- Results are typed first and rendered second: an aligned table for people
  and one JSON document for programs. The JSON is a contract defined by a
  CUE schema under `api/` and vetted in the quality floor. stdout carries
  the result only; diagnostics go to stderr.
- Every failure carries a public numbered and named error code from a
  published catalogue, and the exit code tells a negative answer, a usage
  error, a refusal and a failure apart.
- **BREAKING** Nothing the binary emits refers to a decision record, a
  design decision, a task, a tracker id, a change name, a board suite or a
  register row. The plan no longer prints evidence anchors or rule
  identifiers; it states derivations in plain words. Three checks enforce
  the ban.
- The tool is never interactive: where a question would go to a user, the
  command fails or takes an option that states the answer.
- A new crate `dpaa2-cli` owns the `dpaa2ctl` binary. `dpaa2-tools` keeps
  the convergence engine as a library and loses its binary and its argument
  parser (ADR-0018 amendment).
- Family commands share one mechanism: one trait per verb, generic parse,
  dispatch and render, and one declarative table that defines which family
  has which verb.
- The CLI is tested at four layers: command tree, in-process runs on the
  fake board, the real binary through `trycmd`, and the existing board
  suites under the new command names.

This change alters no business logic. It is the presentation layer between
the operator and the library; convergence, planning, admission, rollback
and every family judgment stay as they are.

Out of scope, recorded as candidates: mutating object verbs (change 2 of
this epic), `mc metrics` with Prometheus output (bead
`dpaa2-controlplane-8xgi`), a TUI (bead `dpaa2-controlplane-i6sf`),
renaming `dpaa2-tools`, and breaking up the engine module.

## Capabilities

### New Capabilities

- `cli-command-tree`: the four parents, the closed verb vocabulary, the
  argument grammar, the option set, non-interactivity, and the single
  family-by-verb table that defines the tree.
- `cli-output-contract`: the table and JSON forms, the per-verb table
  shapes, the JSON schema contract, the stream discipline, color, the trace
  file, and the ban on process references.
- `cli-error-codes`: the public error catalogue, the rendering of a failure
  in both forms, `--explain`, and the exit codes.
- `object-commands`: `object <family> list` and `show` for every family the
  board reports, identity forms, and the read-only guarantee.
- `mc-commands`: the board-wide read commands and the readiness wait.

### Modified Capabilities

- `provisioning-cli`: the command set becomes the `intent` parent; apply
  stops writing link files; status loses the detail view, which moves to
  `object show`; plan renders derivations without process references; the
  backend option is renamed.
- `system-integration`: the provisioning unit runs `systemd service apply`,
  which composes convergence and the naming step; `systemd service plan`
  previews both.
- `quality-floor`: the floor gains the process-reference checks and the
  schema vet over the CLI's JSON snapshots.

## Impact

- **Crates**: new `crates/dpaa2-cli` (binary `dpaa2ctl`, depends on
  `dpaa2-tools`, `dpaa2-api`, `dpaa2-config`, `dpaa2-mc`, `dpaa2-hal`,
  `dpaa2-trace`, `clap`, `serde`, `serde_json`, `anstyle`; dev: `insta`,
  `trycmd`). `crates/dpaa2-tools` drops `main.rs`, `render.rs`, the `clap`
  dependency and the render tests. Library crates receive text-only
  rewording of operator-visible strings.
- **New dependency**: `trycmd`, development-only (granted, ruling R23).
  `anstyle` is already in the lockfile through `clap`.
- **Data**: new top-level `api/` holding the CUE result schema and the
  error catalogue.
- **Packaging**: `packaging/systemd/dpaa2-provision.service`,
  `packaging/README.md` and `packaging/install.sh` switch to the new
  commands and the new crate.
- **Harness**: the `dpaa2-verify` script generator emits the new command
  names. Committed board suite scripts stay as records.
- **Checks**: `scripts/checks/` gains the reference scans and the schema
  vet, wired into `quality-floor.sh`.
- **Docs**: ADR-0029 (new), ADR-0018 (amended), `CONTEXT.md`, `README.md`,
  `docs/ROADMAP.md`, the crate list in `CLAUDE.md`.
- **Board**: no dedicated sitting gates this change; the existing suites
  run under the new names at their next sitting.
