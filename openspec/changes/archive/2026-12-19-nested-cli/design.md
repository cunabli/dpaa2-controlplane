## Context

`dpaa2ctl` lives in `crates/dpaa2-tools` beside the convergence engine.
`main.rs` (1,082 lines) parses a flat command set and `render.rs` (1,923
lines) prints results through about 150 hand-written print calls; `scan`
prints a debug-formatted value. Diagnostics go to stdout through the
default `tracing` writer. Help text is taken from developer comments, so it
cites decision records. No test starts the binary or passes through
argument parsing: the 37 snapshots call render functions directly.

The engine half of the crate (`engine.rs`, `status.rs`, `link.rs`) has no
argument parsing and two print calls. No other crate depends on
`dpaa2-tools`. ADR-0018 names a second frontend as the trigger to
restructure the crate.

The library exposes reads for every family through two seams: `McControl`
(observe, inventory, per-family observations) and `WireRead` (one family's
read per probe, including the attribute reads of dpci, dpdcei, dpdmai and
dprtc; dpaiop and dpdbg have no probe). A backend that cannot carry a probe answers
`Error::NotCarried`.

Constraints, from the rulings on epic `dpaa2-controlplane-zkxr`:

- No business-logic change. The engine, the planner, admission, rollback
  and the family judgments are not edited, apart from text-only rewording
  of operator-visible strings (R19, R27).
- The tool is never interactive (R11).
- No new dependency except `trycmd`, development-only (R23).
- No procedural macro crate and no code generation for Rust (R27).

## Goals / Non-Goals

**Goals:**

- One nested tree under four parents, with one vocabulary and one argument
  grammar (R2, R8, R9, R13–R18, R21).
- Every result available as a table and as one JSON document under a
  schema; every failure as a coded error (R5–R7, R20).
- No process reference reachable from the binary, held by checks (R19).
- Read access to every family through `object <family> list|show` (R17).
- The binary testable end to end without a board, with no test-only switch
  in the product (R23).
- A frontend crate separate from the engine library (R24).

**Non-Goals:**

- Mutating object verbs (change 2).
- `mc metrics`, a Prometheus exporter, a TUI (R15, R25).
- Input documents for plumbing commands (R12).
- Renaming `dpaa2-tools` or splitting `engine.rs` (R24).
- Any new board judgment, plan step or admission rule.

## Decisions

### D1. The frontend moves first, verbatim, then grows in place

The first code task moves `main.rs`, `render.rs` and the render tests into
a new `crates/dpaa2-cli` unchanged, leaving `dpaa2-tools` a library without
`clap`. The existing snapshots must pass without re-recording: the move is
proven by an empty snapshot diff. The nested tree then grows beside the
flat commands, and one cutover task deletes the flat commands and switches
packaging and the harness generator.

Alternative: build the new crate empty and delete the old frontend at the
end. Rejected: two packages cannot both own a binary named `dpaa2ctl`, and
the product would have no working binary on the branch between the two
points.

```mermaid
graph LR
  cli[dpaa2-cli: dpaa2ctl] --> tools[dpaa2-tools: engine]
  cli --> api[dpaa2-api]
  cli --> config[dpaa2-config]
  cli --> mc[dpaa2-mc]
  tools --> api
  tools --> mc
```

### D2. One run function; the board is seated on demand

`main` collects arguments, the environment facts the color policy needs and
the two output streams, and calls one function that returns the exit code.
The function receives a board provider instead of a seated backend: a
command that needs no board (`intent check`, `--explain`, help, usage
errors) never opens one. `main` passes the provider that seats the real
backends as today (ledger routing, `--backend restool` forcing restool).
Tests pass a provider that hands out the library's fake board.

Alternative: a hidden `--backend fake` option. Rejected by R23: no
test-only switch ships.

### D3. A command returns a typed report; rendering is separate

Each command builds a report value and returns it. A report implements
`serde::Serialize` for the JSON form and one table trait for the text form.
Reports are view types owned by `dpaa2-cli`; domain types in `dpaa2-api`
gain no `serde` derive. A report is a Projection in the glossary sense: it
adds no fact to what the library observed.

An error is a report too (D7), so one code path writes both forms.

Alternative: derive `Serialize` on the domain types and print them.
Rejected: the JSON contract would then change whenever a domain type is
refactored, and the core crate would take a dependency for a frontend's
sake.

### D4. One trait per verb, generic dispatch, one family table

`dpaa2-cli` defines one trait per verb. In this change: `List` and `Show`.
Each names the family's argument type (a `clap::Args` struct) and report
type, and has one method that calls the library. Generic code written once
per verb parses, calls, renders in the chosen form, maps an error to its
code and returns the exit status.

One declarative macro holds the family table — one row per family, listing
its verbs — and expands to the `object` subcommand tree and its dispatch.
The table is the single definition of the tree. A test compares it to what
the library can carry, so the CLI and the library cannot drift. Change 2
adds verb traits and extends rows; it does not touch the generic code's
shape.

Per-family argument and report structs are written by hand: they are the
part that differs between families.

Alternatives: a procedural macro (a new crate and opaque code to save a
sixteen-row table) and generation from the CUE interface data (that data
lists firmware commands, and one CLI verb is several of them). Both
rejected by R27.

### D5. Table shape follows the verb

- `list`: flat, one header row, one row per object, a fixed column set per
  family. A nested collection appears as a count or a short summary.
- `show`: indented `key: value` lines, two spaces per level; a list of
  records renders as a sub-table under its key.
- `mc objects`: one block per container, a head line and one line per
  family, following the grammar stated with its line types.
- No column selection or filtering in table form. Row narrowing by an
  argument such as `--container` is allowed: it narrows what is read.

All text is printable ASCII in every mode.

### D6. The JSON contract and its schema

- One JSON document per invocation on stdout, terminated by a newline.
- Every document carries `kind` and `schema_version`. A `list` document
  carries `items`.
- Keys are snake_case and equal the option names with dashes replaced
  (`--num-queues`, `num_queues`); the table label is the same words in
  upper case.
- Values are raw: numbers as numbers, identities as `family.N` strings, MAC
  addresses in canonical colon form, no units folded into strings.
- A reading the board could not give is `null` in JSON and the word
  `unknown` in a table, never zero or empty. This keeps the honest-unknown
  rule of the existing detail views.
- The schema is hand-written CUE in a package under `api/`, with closed
  definitions. The quality floor runs `cue vet -c` over every committed
  JSON snapshot the CLI tests produce. Each constraint class ships a
  refusal fixture, as the existing schema rule requires.
- No Rust is generated from CUE and nothing validates at run time.

### D7. Errors are coded reports

- The catalogue is authored as CUE under `api/` and exported to a
  git-tracked JSON file that the binary embeds; the floor's drift check
  covers the export. Each entry holds the number, the name, a one-line
  summary and a long explanation of why the failure is flagged and what
  its impact is; it prescribes no solution. One code is one distinct
  reason, whichever backend was in use; an entry names a backend only
  where that backend is the cause.
- Numbers are allocated once and never reused or renumbered. Hundreds group
  by class: tool and host, intent file and intent refusals, capacity and
  admission, consent, board and firmware, mid-run failure and rollback.
  Inside a class codes run in order without gaps; a new code takes the
  next number.
- The mapping from library errors and refusals to codes lives in
  `dpaa2-cli` as one table matched by type. The library's error and
  refusal types stay open to new variants, so each match carries one
  catch-all arm that gives an unknown variant the `unclassified` code: a
  CLI that falls behind the library still reports, with the library's
  message. A variant the table names that no longer exists fails the
  build; a test compares the variants the table covers with the library's
  published variant lists and fails on one without a code. A refusal
  reaches the CLI as its type, never as text inside a general error. A
  test loads the catalogue and fails on a removed or renumbered entry
  against a committed list.
- Text form on stderr:
  `error[E0201]: board-budget-exceeded: <message>`, one block per reason,
  followed by an indented `object:` line where it applies.
- JSON form on stdout: `kind: "error"` with an `errors` list, one entry per
  reason and also for a single one; an entry holds `code`, `name`,
  `message`, `object` and `firmware_status` (the raw firmware status, or
  `null`). For a failed run the document also lists what was undone and
  what remains.
- `--explain <CODE>` prints the catalogue entry and exits 0; an unknown
  code is a usage error.

### D8. Exit codes

| Exit | Meaning |
|---|---|
| 0 | Done, or the answer is yes. |
| 1 | The answer is no: `intent status` found differences, `mc wait-ready` timed out. |
| 2 | Usage error. |
| 3 | Refused before acting; the board is unchanged. |
| 4 | Failed while acting; the error report says what was undone. |

`intent plan` and `systemd service plan` exit 0 whenever they produce a
plan, with or without planned work; a plan that would be refused exits 3.

### D9. Streams and diagnostics

stdout carries the report only. The `tracing` subscriber writes to stderr.
The default level shows warnings and errors; `-v` info, `-vv` debug, `-vvv`
wire-level; `-q` errors only. `RUST_LOG`, when set, overrides the flags.

### D10. Color is a pure policy

One function decides color from the `--color` choice, whether the stream is
a terminal, and four environment facts (`NO_COLOR`, `CLICOLOR_FORCE`,
`TERM`, `COLORTERM`). In `auto`, color needs a terminal that positively
declares it: `COLORTERM` set, or a `TERM` that names a color terminal. A
plain `vt220`, `vt102` or `dumb` gets none. JSON is never colored. Only the
eight basic colors and bold are emitted, as `anstyle` styles; no cursor
movement, line rewriting, progress display or hyperlink. The function is
tested as a table.

Palette: green for as-wanted, up and create (`+`); yellow for pending,
change (`~`) and warning; red for error, down and destroy (`-`); bold for
headers and identities. Every colored cell also states its meaning in a
word or symbol.

### D11. `--trace <FILE>`

When given, the file is created before the board is asked for; a file
that cannot be created refuses the command before it acts. The provider
attaches a JSON exporter to the capture log of the backend it builds
(ADR-0027), so the exporter sees every frame as it is stamped, the
sessions a later session discards included. One seat point, which every
command passes through, writes the document to the file when the command
ends, on success and on failure alike. The CLI adds no witness and wraps
no backend. The file holds what the portal carries; a family that rides
restool leaves no frame in it.

[Supersedes the first form of this decision, which wrapped the backends
in the recorder: the recorder journals only successful mutating verbs,
and the backend clears its log between sessions, so neither sees a whole
invocation (rulings on bead `dpaa2-controlplane-zkxr.9`).]

### D12. The process-reference ban

The banned pattern covers decision record numbers, design-decision and task
numbers, tracker ids, change names, board suite ids and register row ids.
Three checks hold it:

1. A test walks the whole command tree, renders every help page and fails
   on a match.
2. A floor script scans every committed CLI snapshot.
3. A floor script scans string literals in non-test source of every crate.

Checks 2 and 3 land in the first task group in report-only mode and flip to
enforcing in the last, when the tree is clean.

Operator help is written in the help catalogue under `api/help/`, keyed
by command path and option name, and the CLI fills its command tree from
the catalogue's export at start-up; no help text is written in Rust. A
short line (at most 60 characters) is the `-h` text and optional
paragraphs extend it under `--help`. Every help line and every error
sentence follows one voice, written once in `api/README.md`. Developer
comments keep their anchored references; they are not help text.

The plan stops printing rule identifiers and evidence anchors. It keeps the
derivation an operator can act on, in plain words: which declared construct
an object comes from and which declared values sized it. The library's
provenance fields are not edited; the reports do not project them.

### D13. `systemd service` composes over `intent`

`systemd service apply` calls the same engine entry as `intent apply`, with
the same shared option struct (`--allow`, `--on-failure`, `--deadline`,
`--prune`) and the same file the global `--config` names, then runs the
existing link step: write the files, reload udev, trigger the renames.
`systemd service plan` shows the `intent plan` report followed by the files
and renames it would make. The dependency points one way: nothing under
`intent` knows the host step.

`intent apply` and `intent status` show each declared port's current
kernel interface name as an observation. Neither acts on it, and neither
judges by it: a port whose board side matches is converged whatever the
kernel calls its interface.

### D14. Board-wide reads

| Command | Source |
|---|---|
| `mc version` | the firmware version read, and the version the tool is built for |
| `mc objects` | the pool observations per family and the container observations |
| `mc capacity` | the inventory ceilings and the pool observations |
| `mc backend` | the ledger projection, under the `--backend` choice |
| `mc wait-ready` | the existing readiness probe |

### D15. Carry-over is shown by diffs

Existing snapshots and engine tests move with their code and keep what they
assert. A snapshot is re-recorded only where a ruling changes text on
purpose (command names, removed anchors, renamed options), and each
re-recording is reviewed as a diff in its task.

### D16. Four test layers

1. Command tree: `clap`'s self-check, a help snapshot per command, the
   reference walk, the family table against the library, option names
   against JSON keys.
2. In-process runs on the fake board through the run function: stdout,
   stderr and exit code snapshotted in both forms.
3. The real binary through `trycmd`: help, version, `--explain`, usage
   errors, `intent check` on sample files, color on and off. The case files
   are the examples the README shows.
4. The board: the existing suites, generated with the new command names.

### D17. The crate is modular by outcome; shared behavior is written once

The module tree mirrors the command tree. A command path is a module
path: `intent plan` lives in `intent/plan.rs`. One command module holds
that command's argument type, its report type and its run function, and
nothing of another command.

```
crates/dpaa2-cli/src/
  main.rs          seats the real board provider, calls run
  lib.rs           the run function
  cli.rs           global options and the four parents; wiring only
  board.rs         the board provider
  trace.rs         the --trace file
  intent/          check.rs  plan.rs  apply.rs  status.rs
  mc/              version.rs  objects.rs  capacity.rs  backend.rs  wait_ready.rs
  systemd/         service/plan.rs  service/apply.rs
  object/          verbs.rs (one trait per verb)  dispatch.rs (generic)
                   table.rs (the family table)   families/<family>.rs
  report/          the report contract; table.rs  json.rs  color.rs
  error/           catalogue.rs  mapping.rs  exit.rs
```

A parent's `mod.rs` declares its commands and holds no behavior. Shared
modules (`report`, `error`, `board`, `trace`) know no command. Command
modules depend on the shared modules and never on each other, with one
allowed edge: `systemd::service` calls `intent` (D13). `object/families/`
holds one file per family with that family's argument and report types and
its verb implementations.

Behavior that is the same for many commands is written once, as a generic
function where types suffice and as a declarative macro where the
repetition is in declarations. Four tables carry the contract:

| Macro table | One row declares | It expands to |
|---|---|---|
| commands | a command under a parent and its module | the parser's subcommand enum and the dispatch to the module's run function |
| families (D4) | a family and its verbs | the `object` subtree and its dispatch |
| report | a report type's fields, once | the type, its JSON keys, its table labels and column order, so the three names of an attribute cannot differ (D6) |
| error codes (D7) | a library error or refusal, its code and name | the exhaustive mapping and the lookup `--explain` uses |

Adding a command is one row and one module. Adding a family is one row and
one file. No dispatch `match` over commands or families is written by
hand.

Two tests hold the layout: one walks the command tree and fails when a
command has no module at its path; one fails when a command module imports
another command's module outside the allowed edge. The moved `main.rs` and
`render.rs` (D1) are dissolved into this tree as each command is ported,
and the cutover task leaves neither file's flat content behind.

Alternatives: one module per parent holding all its commands (the shape
being left: a 1,900-line renderer), and layering by technical role
(`args/`, `render/`, `run/`), which scatters one outcome over three places
and makes "what does `intent plan` do" a search.

## Risks / Trade-offs

- [An argument mapping the fake board accepts is wrong on hardware] → This
  change adds read commands and renames only; every mutating path is the
  engine entry the board suites already prove. The risk is carried by
  change 2 and recorded there.
- [The public error catalogue is a permanent commitment written early] →
  Numbers are allocated per class with room, the removal test makes a
  withdrawal a deliberate act, and names follow the glossary.
- [The schema check is only as wide as the snapshots] → A test fails when a
  command in the tree has no JSON snapshot.
- [Hand-run `intent apply` leaves kernel default interface names] → The
  report names the kernel interface per port and the command that renames.
- [Text rewording in library crates breaks tests that match strings] →
  Rewording happens in one task after the scan lists every hit; assertions
  are updated in the same commit and reviewed as a diff.
- [A color-capable serial login gets color in `auto`] → `NO_COLOR` and
  `--color never` override; the board check is an open question below.
- [The floor needs `cue` for a new lane] → The floor already requires it
  for the interface data.

## Migration Plan

1. Move the frontend into `dpaa2-cli` with an empty snapshot diff.
2. Grow the tree and the contracts beside the flat commands.
3. Cut over in one task, after every detail view has its `object show`
   home: delete the flat commands, switch the unit, the packaging notes
   and the harness generator.
4. Roll back by reverting the cutover commit; the flat commands are intact
   until it.

Committed board suite scripts are records of what ran and are not edited.

## Open Questions

Each question carries its answer.

- Which family reads reach the board for the tier-C families. dpci,
  dpdcei, dpdmai and dprtc have a `WireRead` probe, so each has `show`.
  dpaiop and dpdbg have no probe: both are list-only, and no `show` is
  stubbed.
- Whether a DPNI statistics read is exposed above the hardware layer. It
  is not: the statistics read exists only in `dpaa2-hal`. `object dpni
  show` carries no counters in this change; the gap is owed to the
  follow-up change (bead `dpaa2-controlplane-flx` records it).
- The file form of `--trace`. It is a JSON document in the CLI's
  snake_case (kind `trace`, `schema_version`, an `attempts` list, each
  attempt with its seq, family, verb, provenance, command and outcome,
  frames as lowercase hex), written by an exporter in `dpaa2-trace` behind
  a cargo feature and attached to the portal backend's capture log
  (ADR-0027, D11). It holds every portal frame of the invocation; the
  harness's journal witness keeps its own form.
- The `TERM` value of the board's serial login. The USB serial console
  reads `vt220`, so `--color auto` prints no color there; an ssh login
  reads `xterm-256color` and gets color.
