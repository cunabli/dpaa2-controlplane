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
  - `root.cue` — the kinds that belong to no command parent, such as what
    `--explain` prints, and `#Trace`, the file `--trace <FILE>` writes. A
    trace is a file, not printed output, so `#Document` does not hold it; the
    check vets a snapshot named `*__trace.snap` against `#Trace`.
- `error/` — package `error`: the error-code catalogue (see "Error codes").
- `help/` — package `help`: the help catalogue (see "Help text").
- `gen/` — what is exported from the CUE sources, never edited by hand:
  `error.json` and `help.json`, the catalogues' exports.
- `_fixtures/` — hand-written vet fixtures, one folder per package:
  - `output/` — vetted against `#Document`, or `#Trace` for a trace file.
  - `error/` — vetted against the catalogue's `#Entry`.
  - `help/` — vetted against the help catalogue's `#Command`.

  Each fixture is one `.cue` file in package `fixtures`, the form of
  `data/_fixtures/`: it imports the package under test and binds its value
  to the definition, as in `document: output.#Document & {...}` or
  `entry: catalogue.#Entry & {...}`. In each folder, `accept_*.cue` must vet
  green; each `refuse_*.cue` must fail, and its `// expect:` header line
  holds a substring the vet output must contain (a field path and the
  reason, not an error count).

  A refusal fixture stands for one kind of constraint, not for one document
  kind. A new document kind needs no accept fixture: its committed JSON
  snapshot is already vetted by the same check. So the folders grow slowly.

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
4. For a new kind of constraint, add a `refuse_*.cue` fixture with its
   `// expect:` header under `_fixtures/output/` and bump the refuse count
   in `scripts/checks/cli-contract.sh`.
5. Run `sh scripts/checks/cli-contract.sh`: it vets the module, every JSON
   snapshot, and the fixtures. `cue` (0.17.1) is expected on PATH.

## Voice

One rule governs every sentence dpaa2ctl prints for a person: an error's
summary, detail and explanation, and the help of a command or an option.

- Purpose: say what happened and what it means for the operator, or what
  a command or an option is for; not how the tool works inside.
- Tone: active voice, present tense, plain words. No internal labels: no
  decision record, task, change or test-suite id, no C macro or firmware
  constant name, no Rust type or method name, no error number.
- Size: an error detail is one line. A help line (`-h`) is one line of at
  most 65 characters; `--help` may add paragraphs.
- Form: no backticks or other markup in terminal text. Help never repeats
  what clap prints itself: `[default: ...]` and `[possible values: ...]`.

A detail slot may carry a value the tool does not write, such as a
backend's own message; the sentence around it follows the rule. A firmware
status travels in the JSON report's `firmware_status`, never in a sentence.

## Help text

Every help text dpaa2ctl prints comes from `help/`; the CLI fills its
command tree from the export at start-up, and no help text is written in
Rust. The text follows "Voice".

- `help/entry.cue` — `#Command`, and the rule that entries are keyed by
  command path: the words typed after `dpaa2ctl`, such as `intent plan`;
  the root is `dpaa2ctl`. An entry holds `short`, the `-h` line, and may
  hold `long`, the paragraphs `--help` adds. Under `options`, each option
  of the command is keyed by its long name and each positional by its id,
  with the same `short` and optional `long`. An option or positional may
  also hold `invalid`: a map from a reason name to the one sentence the
  tool prints when it refuses a value for that reason. A refused value is
  worded there, never in Rust and never by the library's own error text.
- `help/global.cue` — the root and the options every command accepts;
  `intent.cue`, `object.cue`, `mc.cue`, `systemd.cue` — one file per
  first-level command.
- `gen/help.json` — the export of the whole package; the binary embeds it.
  It is committed, and the check fails when it differs from a fresh export:
  `cue export ./help --out json --force --outfile gen/help.json` from
  `api/`.

A test walks the command tree both ways: every command, option and
positional has an entry, and every entry names one that exists.

## Error codes

Every failure dpaa2ctl reports carries a code, `E` and four digits, and a
name, lower-case words joined by dashes. `dpaa2ctl --explain <CODE>` prints
the entry of a code.

- `error/entry.cue` — `#Entry`, and the rule that entries are keyed by
  code. An entry holds the code, the name, a one-line summary of what
  happened and an explanation: why it is flagged and its impact (see
  "Adding a code"). An entry may also hold a `detail`: one line of
  printable ASCII that an error report carries in place of the summary.
  A slot `{field}` in it names a field of the failure, and the CLI fills it
  with that field's value, as in `port '{port}': {dpmac} is not on this
  board.` `--explain` does not print the detail.
- `error/<class>.cue` — the entries, one file per class (see the table
  below), all in package `error`: `tool.cue`, `intent.cue`, `capacity.cue`,
  `consent.cue`, `board.cue`, `run.cue`.
- `error/run.cue` also holds `steps`: each step of a run, keyed by lower-case
  words joined by dashes, with what it does in plain words. A mid-run
  failure's detail names its step with the words, and the JSON report
  carries the key under `step`. A key, like a code's name, is permanent
  once shipped; its words may be reworded.
- `gen/error.json` — the export of the whole package; the binary embeds it.
  It is committed, and the check fails when it differs from a fresh export.
- `error/published.txt` — every shipped code, one `CODE name` line each,
  sorted by code.

A code is permanent. Once its line is in `published.txt`, the code is never
reused, renumbered or renamed, and the line is never changed or removed. A
test fails when a published code leaves the catalogue or changes its name.
A summary or an explanation may be reworded.

The hundreds name the class. Inside a class, codes run in order without gaps; a new code takes the next number.

| Codes | Class | File |
|---|---|---|
| `E00xx` | the tool and the host | `tool.cue` |
| `E01xx` | the intent file and intent refusals | `intent.cue` |
| `E02xx` | capacity and admission | `capacity.cue` |
| `E03xx` | consent | `consent.cue` |
| `E04xx` | the board and firmware | `board.cue` |
| `E05xx` | mid-run failure and rollback | `run.cue` |

### Adding a code

1. Take the next number in its class and add the entry to that
   class's file under `error/`. One code names one distinct reason.

   The explanation says why the tool flags this, not what to do about it,
   as `rustc --explain` does. In two or three short paragraphs it states
   what the tool found; why that is refused or fails, meaning the
   hardware, firmware, kernel or model limit behind it; and the impact,
   meaning what would have happened had the tool gone on, or what state
   the run and the board are left in. It prescribes no solution. Every
   causal claim holds in the code that raises the failure; where the cause
   is not known, the entry says only what is known.
2. Append its `CODE name` line to `error/published.txt`.
3. Export: `cue export ./error --out json --force --outfile gen/error.json`
   from `api/`, and commit the JSON with the source.
4. Run `sh scripts/checks/cli-contract.sh` and the `error` tests of the
   `dpaa2-cli` crate.
