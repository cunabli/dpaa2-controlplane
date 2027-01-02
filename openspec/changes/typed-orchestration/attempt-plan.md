# typed-orchestration: plan of the fast attempt

Written 2027-01-02 at the end of the grilling session, to be read in full
by the session that runs it. It is self-contained with: seed bead
`dpaa2-controlplane-4g87` (outcomes O1 to O6, guardrails, rulings G1 to G9,
the prototype result), `docs/architecture.md`, `CONTEXT.md` section
"Library layers", and `survey/` beside this file.

Beads: epic `dpaa2-controlplane-q11a`; stages 0 to 7 are its children
`.1` to `.8` in order, stage 8 is `.9` (held), the close-out is `.10`.
The seed bead stays open beside the epic.

## What the user ordered (2027-01-02)

- One change, `typed-orchestration`. Propose it, commit it, work in new
  worktrees, with a multi-agent workflow, faster than the usual one task
  at a time.
- Cheaper agents do the mechanical work, as usual: `opus55-developer`
  (no `model` parameter) for substantive code, a haiku-model agent for
  mechanical parcels (row filling from a pattern, pure moves, renames).
- The same test bar as always. Tests follow the code.
- A code review at the end, to converge.
- The outcome aimed at is what the session agreed on verbs, acts, the
  journal and composition.
- Label before plug is the only behaviour change.
- The user assumes the Quint models do not change. Any need to change one
  is surfaced, not done silently.
- Nothing is pushed.

## Rulings that bind every stage (full text on the seed bead)

- Act: one board-changing MC command or kernel write. An act changes the
  board at most once; a backend may read whatever it needs to carry that
  one change. Restool's trailing `dprc sync` is the one named exception.
- Verb: for one family and one action, the typed order of its acts,
  stated once as a pure typestate in `dpaa2-api` `families/`, one macro,
  one row per family action. It performs no IO, no reads, no judgment.
  It forbids only an order the MC or kernel refuses, or one the next read
  could not recognise. Conditional acts are operands the caller passes.
- Mutation (plumbing flow) and pass (reconciler unit) both issue verbs;
  each drives the verb its own way (the mutation checks after each act,
  a pass does not). The reconciler does not gain the mutation's reads.
- Journal: one row per verb. A completed verb's row is identical to
  today's. A verb that failed after an act landed leaves a row that says
  how far it got; the error names the verb, the failed act and the
  numbered object. This modifies the spec sentence "a failed verb leaves
  no journal row".
- `McControl` keeps its name for what a backend provides: the 13 reads
  and the 14 single-command changes. Its 10 multi-command sequences keep
  their method names and move to the run, which issues each as a verb.
- Renames only where this change already reshapes the thing.

## Defaults taken by the main loop, NOT ruled by the user

Each is the option that changes least and fits the rulings. The final
report lists them again so the user can overturn any.

| # | Open point | Default |
|---|---|---|
| D1 | Tests that pin an order inside a backend (seed S4) | Tests through a public method stay unmodified. A test that calls a sequence on a backend value moves its receiver to the run. The six `wire.rs` `composite_*` tests are replaced by one test on the verb table. Every edited or deleted test goes in the ledger with its reason. |
| D2 | Reconciler sequences with no plumbing twin (seed S2): dpni-to-dpni link order, VFIO re-bind, pool reclaim | Each keeps today's behaviour: its own row, or a pass-level composition of existing acts. No unification. |
| D3 | Rescan inside restool's port connect | Stays inside the restool backend under the named exception. The connect row is plug, connect. |
| D4 | How an act names the root (seed Q-b) | Unchanged: acts carry resolved container numbers. No banked record changes shape. |
| D5 | Connect ancestor (seed Q-c) | Stays the root, supplied by the run. `connect_ancestor` loses its two ignored arguments. |
| D6 | Rollback class (seed Q-d, second half) | Same logic; the root comes from the run, not from a constant. |
| D7 | `Container<Phase>` typestate (seed Q-f) | Left as it is, beside the verbs. |
| D8 | Name of the run value (seed Q-g) | `Run`. The existing `pipeline.rs` enum `Run` (what a run comes to) is renamed `RunOutcome`; `Step` is renamed `Pass`. |
| D9 | Kernel writes | The act type is an enum over the MC single command (`Primitive`) and the kernel write, so `dprc bind` is a row. |
| D10 | `dpaa2-tools` depending on `dpaa2-mc` | After the pool and population sequences move, the product dependency is dropped if nothing else needs it; otherwise what needs it is reported. `default_dpio_cfg` and `dpcon_default_priorities` move to `dpaa2-api`. |
| D11 | Until the flip, the reconciler and the plumbing need different label and plug orders | Each pool family has its ruled row (create, label, plug with the plug as an operand) and a second, plainly named legacy row (create, plug, label) used only by the reconciler. Stage 8 deletes the legacy rows. |
| D12 | Inherited items: dpni probe failure in a kernel-bound child, `PairEnd`, the holder carried by the run, `created_standing` | Out of the attempt. They stay open on the seed. |

## The Quint models

- Stages 1 to 7 edit no `.qnt` file. If a stage finds it must, it stops
  and reports; it does not edit.
- Two model additions are already known and are surfaced to the user
  before any of them is written:
  1. Stage 8 cannot be done without a model change.
     `models/families/pool_lifecycle.qnt` states the reconciler's create
     and plug as one step with no label, so it cannot express a labelled,
     unplugged object or its repair. The model is the specification, so
     the model changes first.
  2. Outcome O2 asks for a test holding the model's verb list equal to
     the Rust table. `models/orchestration/mutation.qnt` holds no family,
     so that list does not exist in any model today. It would be a new
     table, not an edit of an existing law.

## Stages

The workflow runs stages 1 to 7 and then stops. Stage 8 is held for the
user: it is the one behaviour change, it needs the model change above,
and it owes a board sitting.

| Stage | Content | Agent | Base | Parallel |
|---|---|---|---|---|
| 0 | Branch `refactor/typed-orchestration` in a new worktree off `main`; the drafts (`docs/architecture.md`, `CONTEXT.md`, this folder) move there; `/opsx:propose typed-orchestration` through its skill; epic and one bead per stage; commit | main loop | `main` | no |
| 1 | Verb framework in `dpaa2-api` `families/` (start from the prototype on branch `worktree-agent-aa9f435ef6d65749e`, module renamed out of its prototype name); the act enum (D9); the three detectors of O1, O3, O4, report-only, wired into the quality floor; the dpbp canary end to end on the production route, restool and the fake; canary cost recorded | `opus55-developer` | 0 | no |
| 2 | The other nine sequences as rows (D11 legacy rows included); `composed_create`, `After`, `create_and_plug`, `pool_create`, the in-method `stamp_label` calls and the hand-written dispatch dpio create deleted | haiku-model agent, from the canary as the pattern; `opus55-developer` takes over after two failed gates | 1 | no |
| 3 | Fake board: its creates run through its own single commands; its fault knobs keep one stated meaning | `opus55-developer` | 2 | with 4, 5 |
| 4 | Error and journal: which act failed, the created object's number, one row per verb that says how far it got; the wire journal stops comparing with a hard-coded root | `opus55-developer` | 2 | with 3, 5 |
| 5 | Pure move: `dpaa2-mc` `pool.rs` and `populate.rs` sequences to `dpaa2-tools` `orchestration/`; the two default configs to `dpaa2-api` (D10) | haiku-model agent | 2 | with 3, 4 |
| 6 | The run value (D8): built where the frontend assembles the backends, holds the backends, the root and the journal, the only issuer of a verb; the 10 sequence methods become its methods; `McControl::root` and the `answer` class of `verbs!` deleted; the 44 root lookups and the loose root arguments go (D5, D6) | `opus55-developer` | 3+4+5 merged | no |
| 7 | Composition: `engine.rs` dissolved into passes under `orchestration/` that ask the run for verbs; the plumbing's verbs of `orchestration/mutation` use the same rows, driving them with their checks; detectors of O1, O3, O4 flipped to enforcing | `opus55-developer` | 6 | no |
| 8 | HELD. Model first; legacy rows deleted; the repair pass; the aged-board fixture and the fixpoint test; the board suite scripted | n/a | 7 | n/a |

Stages 3, 4 and 5 each run in their own worktree off the stage 2 commit
and are merged in that order; a merge conflict is a stop.

## The bar for every stage

- `scripts/checks/quality-floor.sh` green, and the pre-commit lints on
  the staged whole (`RESTOOL_PATH` set in a linked worktree;
  `CARGO_INCREMENTAL=0`).
- No test is weakened. A test is edited only because the code it names
  moved or changed receiver, and every such edit is one ledger line:
  test, what changed, why. A test that fails for any other reason is a
  stop.
- The backend unit tests that pin command order on the production route
  and on restool pass unmodified through stage 7 (the prototype showed
  they do for two sequences). They are the wire guard; no banked-record
  replay checks command order.
- One commit per stage on the branch, bead closed first, with the
  `Change:` and `BeadId:` trailers. Nothing is pushed.
- Stop rule: a stage whose agent tokens pass twice the canary's stops the
  workflow and reports.
- Every parcel brief carries: the rulings above, the defaults table, the
  paths of `docs/architecture.md` and `survey/`, a "settled decisions, do
  not revisit" block, full-word identifiers, no new dependency, no
  install or download (report BLOCKED with the exact command), new files
  follow the crate's existing layout with each path named in the brief.

## What comes back

1. The branch, building, or the stage it stopped at and why.
2. The ledger of edited and deleted tests.
3. The defaults table with what each one cost or broke.
4. Agent tokens, tool uses and changed lines per stage.
5. Anything a stage found that needs a model change.
6. Then the code review of the whole branch, and the user's call on
   stage 8.

## Cost

The prototype used 179,810 agent tokens for two sequences and the move
map. The estimate for stages 1 to 7 is 2 to 4 million agent tokens over
seven implementation agents plus the final review. It is scaled from that
one measurement and is not a bound; the stop rule is the bound.

## Ruled during the attempt (2027-01-02)

- D13, default of the main loop: the fake board's part of the dpbp canary
  moved from stage 1 to stage 3, which settles the fake's fault switches.
- Stage 6, ruled by the user (option c): the ten sequence methods stay on
  `McControl` as thin methods that issue their row on the backend's own
  route, and the run is their only caller. Moving them to the run could
  not hold with the order tests passing unmodified, with today's order
  per route, or with the connect's session and rescan. The stage table
  and the `McControl` ruling above are read with this change.
- Ruled by the user: the two model comments that cite the moved
  population file by its old path are reworded, comment only.
- After the review, ruled by the user: everything the review found is
  done in this one change, by further workflows, in this order: the
  guard fixes (tasks 9.1.1 to 9.1.5), stage 8, then one way into a
  backend (tasks 10.1 to 10.4), then the close-out. The review is
  revisited when that is done.
- Ruled by the user: the options with no wire change. Restool's rescan
  after a connect stays inside the restool backend; restool is a
  fallback and test route, every family rides the portal. The portal
  connect keeps its one session. `McControl` is not needed to support
  several backends, the command carrier already does that; it ends as a
  contract of reads.
- Defaults of the main loop for what the user did not rule, each the
  option with no wire change or the smaller one: (D14) the combined
  move-and-plug assign becomes one command on the carrier; (D15)
  restool's destroy confirmation stays inside the restool backend;
  (D16) the five create rows added at stage 7 stay without a journal
  row, since no pass converges them and a mutation is never rolled
  back, and the recording layer says so; (D17) dispatch keeps refusing
  a dpio shape that is not the default, wherever the method moves;
  (D18) the VFIO bind becomes a row, so D9 stands; (D19) the journal
  file carries the partial marker as an optional field, so banked files
  stay readable; (D20) `create_dpio_seat` is left as it is; (D21) the
  stage 8 model change lands as its own commit without a stop, and its
  diff is in the report; (D22) the review fixes land as their own
  commits, not folded into the stage commits.

