## Why

The library has two stacks under one CLI. The reconciler calls the
41-method contract `McControl`, whose multi-command sequences each
backend writes for itself, in two orders; the object mutations write
their own sequences over the single-command contract. Change
`object-mutations` met this at every stop: a create had two orders, a
failed create named neither its step nor the object it left, and the root
container was looked up from a backend at 44 places. One stack removes
the variance: a library customer and the CLI get the same acts, in the
same order, from the intent path and from the plumbing path
(seed bead dpaa2-controlplane-4g87; `docs/architecture.md`).

## What Changes

The layers are act, verb, then mutation or pass, then the frontend
(`docs/architecture.md`, `CONTEXT.md` "Library layers").

- **O1. A backend carries single changes only.** An act changes the
  board at most once; a backend may read whatever it needs to carry that
  one change. Done when a detector finds no backend method that changes
  the board twice, and `composed_create`, `create_and_plug`,
  `pool_create` and the in-method `stamp_label` calls are gone. The
  restool backend's trailing bus rescan is the one named exception.
- **O2. A family's verb is one typed sequence, stated once.** A verb is
  a pure typestate in `dpaa2-api` `families/`, one macro row per family
  action; an order the MC or kernel refuses does not compile. Done when
  every sequence of two or more board changes in the library is a row of
  the verb table, with `compile_fail` witnesses.
- **O3. The reconciler issues verbs and has no act of its own.**
  `engine.rs` dissolves into passes under `orchestration/`; the
  mutations use the same rows. Done when a detector finds no create,
  label, plug or connect in a pass or a mutation that is not a verb.
- **O4. The run is built once and owns its facts.** One value, built
  where the frontend assembles the backends, holds the backends, the
  root and the journal, and is the only caller of a verb. Done when
  `McControl::root` and the `answer` class of `verbs!` are deleted and no
  function takes a bare root beside a run. **BREAKING** for the public
  library surface of `dpaa2-tools` and `dpaa2-api`.
- **O5. Every state a stop leaves is one the board shows and the next
  pass resumes.** The reconciler's creates label before they plug, and a
  pass plugs an object that is labelled as its own and unplugged
  (ADR-0010 decision 4). This is the one behaviour change. Done when the
  model states the interleaving with a stop between any two acts, the
  census has an aged-board fixture and the fixpoint test, and a board
  sitting kills an apply between the two acts and reads the repair.
- **O6. One journal face.** One row per verb, written by the run, for
  the product and the harness alike. A completed verb's row is what it
  is today; a verb that failed after an act landed leaves a row that
  says how far it got, and its error names the verb, the failed act and
  the numbered object.

What does not change: every CLI command, option, output, error code and
exit code; the full unit and integration suites; the strict fake board;
the detectors already in the quality floor; the board-changing commands
and their order on every route, until the flip of O5.

The closed scope, from the survey in `survey/` and the prototype
(seed bead, note "PROTOTYPE RESULT"): 10 multi-command sequences of
`McControl` (the three destroys with a confirming read change the board
once each); 8 `composed_create` sites and the hand-written dispatch dpio
create; 18 mutation verbs of two or more commands; about 800 lines of
pool, population and VFIO sequences in the backend crate; 44 root
lookups; 66 functions in `engine.rs`, 21 of them board-changing.

Guardrails, binding as task rules: detectors land report-only in the
first group and enforce in the last; dpbp is the canary and a stage
costing more than twice its agent tokens stops the work; no task adds a
verb, an option, a family or a backend command; no board sitting gates
the refactor, only O5; a finding outside the list is named to the user
with its size before any code.

## Capabilities

### New Capabilities

- `typed-verbs`: the act rule for backends, the verb table and its
  typestates, the run as the only caller of a verb, the detectors, and
  the resume law of a stopped create.

### Modified Capabilities

- `rollback`: "Every actuation is journaled as observed": a verb that
  failed after an act landed leaves a journal row that says how far it
  got.

## Impact

- `dpaa2-api`: `families/` gains the verb table; `contract/` keeps
  `McControl` for the 13 reads and the 14 single changes, loses its 10
  sequences and `root`; the act type covers kernel writes; the error and
  journal types gain the failed act and the created object's number.
- `dpaa2-mc`: the composites leave `restool.rs` and `dispatch.rs`;
  `pool.rs` and `populate.rs` sequences move out.
- `dpaa2-tools`: the run; `engine.rs` becomes passes under
  `orchestration/`; the mutations use the verb rows; the existing
  outcome type `Run` is renamed `RunOutcome` and `Step` is renamed
  `Pass`.
- `dpaa2-cli`: builds the run at the board seat; no operator-visible
  change.
- `dpaa2-verify`: drives acts through the same run and journal face.
- `models/`: no model changes for O1 to O4 and O6. O5 needs
  `models/families/pool_lifecycle.qnt` to state a labelled, unplugged
  object and its repair; the verb-table twin of O2 is a new table. Both
  are put to the user before they are written.
- Docs: `docs/architecture.md`, `CONTEXT.md`, a new ADR, ADR-0010,
  `docs/ROADMAP.md` row 22.
