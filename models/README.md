# models/ — the executable object model

Quint models that make the DPAA2 baseline executable. The prose ground
truth lives in `docs/baseline/` (16 family documents distilled into
`object-model.md`); this tree renders it as one state machine the
simulator can drive, so a wrong belief about the Management Complex
fails a check here before it becomes Rust. Process rules: ADR-0002
(formal methods, CI validation), design decisions D2–D5 (ADR-0002, ADR-0003) and D9 (ADR-0006) of
`openspec/changes/verify-foundation`.

## Quint in one minute

[Quint](https://quint-lang.org/) is a specification language from the
TLA+ family: a model is a **state machine** — typed state variables, an
`init` state, and **actions** whose guards say when a transition is
allowed and whose effect says what the next state is. Nondeterminism
(`nondet x = S.oneOf()`) stands in for everything the model does not
control: which object an operator touches next, which pool object a
probe draws. A **trace** is one concrete sequence of states produced by
running actions from `init` — the machine's behaviors are the set of
all such traces.

Three tools consume the same model, with different strength:

- The **simulator** (`quint run`/`test`) executes traces concretely —
  directed ones we script, or thousands of random ones. It *finds*
  violations; not finding one is evidence, not proof.
- **Apalache** is a bounded symbolic model checker: it covers *all*
  traces up to a depth, so within that bound it proves an invariant
  rather than sampling it. That strength costs encoding restrictions —
  hence only explicitly marked invariants run there.
- **ITF** (Informal Trace Format) is the JSON serialization of a
  concrete trace — every state, every variable. A trace frozen as ITF
  is replayable forever: the replayer feeds its steps to the Rust core
  and diffs the code's behavior against the model's states, which is
  what lets one board observation keep guarding the code in CI with no
  board attached.

The precondition to all of it: the model is only as true as the
baseline documents it encodes. Quint proves the *documented laws are
mutually consistent and imply what we think they imply* — it cannot
prove the documents describe the real Management Complex. That gap is
exactly what the evidence tags mark and the phase-5 board suites close.

## What is proven, and by which rung

Cheapest rung first (ADR-0002 §6); a failure stops the validation there.

1. **Typecheck** — every module parses and typechecks.
2. **Simulate** — the machine's guards admit the baseline's canonical
   lifecycle traces and refuse the transitions the baseline forbids.
   Directed runs in `main.qnt` pin both directions; random simulation
   sweeps for runtime errors, deadlocks, and the named state invariants
   of `core/invariants.qnt`, under their baseline ids (`DPRC_I1`,
   `DPNI_I9`, …). Candidates that are action-guard properties or
   Breaking absence-of-assumption witnesses are directed `<ID>Test`
   runs in `main.qnt` instead; candidates not expressible over the
   model state are harness-owned or deferred — `COVERAGE.md` records
   every disposition. The intent corpus rides the same rung: its random
   simulation grows an intent one construct per step from the finite
   alphabet of `intent/alphabet.qnt` and checks `intentInvariants`
   (the compile and plan relationships of `intent/invariants.qnt`) over
   every reachable intent. A second intent machine, `intent/edits.qnt`,
   steps `(intent, board)` through a bounded edit alphabet
   (Add/Remove/Rename/Swap/ConfigEdit + label drift) with converges
   interleaved and checks `identityLaws` — the four ADR-0015 §8–12
   identity-across-time families (frame law, rename self-neutralization,
   converge idempotence, swap correctness) — over every synced state.
3. **ITF replay** — frozen traces from `traces/` replay against the
   Rust core in `cargo test` (`crates/dpaa2-verify`), keeping model and
   code honest against each other with no board attached. The replayer
   projects each observation state of a trace to the reconciler's
   `ObservedTopology`, runs the pure `reconcile()`, and diffs the plan
   against the steps the model actually took.
4. **Apalache** — symbolic checking of the invariants each model header
   explicitly marks; unmarked invariants are simulator-only. Toolchain
   pinned in `package.json`: quint 0.35.0 exact, and
   `config.apalache_version` 0.62.4, the version quint 0.35.0 defaults
   to. Every verify target ends in a real Apalache verdict on this pair;
   `main` is the costliest, at about 5 minutes and 6 GB peak Apalache
   RSS, and the CI job runs it on JDK 21. The marked set
   is all nine state invariants at bounded depth 1: init plus every
   single-step successor class, symbolically — deeper bounds cost tens
   of minutes per step on this machine size, and the simulator already
   covers depth 40 randomly. Empirical constraints the corpus honors:
   `ALL_PARAMS` lives in `families/params.qnt` because the verify-path
   flattener loses sum-type constructors whose only value use is in the
   main module (QNT404), and integer ranges must be constant
   (`machine.MAX_ENDPOINT_PORTS`). The intent corpus's marked subset is
   `intent/alphabet.qnt` `compileLaws` — feasibleAgainstCeilings,
   companionCountsByRegime and isolatedContainerPrivate (INTENT_I7/I8/I9) —
   but it stays simulator-only:
   the model obeys the constant-range rule (`derive` sizes objects under
   `MAX_DERIVED_COUNT`) and the 0.56.1 translator crash is worked around
   (refuse.qnt hoists match-in-arm shapes; quint exits 0 on the server
   error, a silent false-green), yet Apalache's InlinePass inlines
   several full copies of the compile/derive call tree and runs out of
   heap — under a 16G heap it runs out after about 8 minutes in
   InlinePass at 16.8 GiB RSS, with no verdict
   (`docs/findings/quint-model-metrics.md`). The gap is accepted and tracked
   (bead dpaa2-controlplane-gqf.26); only the core state invariants run
   under `pnpm model:verify`.

The board itself is never a CI rung (ADR-0003): board suites are
generated from these models by the `dpaa2-verify` harness (phase 4) and
run by the operator.

What the model does **not** claim: every transition carries an evidence
tag in `core/machine.qnt` `EVIDENCE` — `BoardExercised` (prior work
drove it on the board) or `Read` (stands on source/restool/manual
reading, awaits phase 5). A board failure against a `Read` transition
means "claim was never verified", not "model wrong".
`COVERAGE.md` is the ledger closing the loop: every invariant candidate
from the family docs is modeled, deferred to a named change, or
board-pending — never silently dropped. A cargo test lints it
(`crates/dpaa2-verify/tests/ledger_lint.rs`): its ids match the
baseline tables both ways, its tally matches the recount, every suite
it cites is a committed `board/` directory with a suite-ledger row,
every owning change is a roadmap row, each baseline status cell
agrees with its ledger row, and every dated "verified (V-…)" cell
resolves to a passing run in `board/VERDICTS.json` — a cell edited past
its evidence fails `cargo test`, not a re-read.

## Layout

```
models/
├── core/                 one generic object machine (design D2/D4; ADR-0002, ADR-0003)
│   ├── types.qnt         shared state: CoreState, ObjState, FamilyParams, Evidence
│   ├── containment.qnt   view 1 — DPRC tree, lock stripping, move gates
│   ├── connect.qnt       view 2 — edge legality table, cardinality one
│   ├── create_allocate.qnt view 3 — create gates, pool membership
│   ├── pools.qnt         view 4 — draw census predicates
│   ├── lifecycle.qnt     view 5 — pure CoreState -> CoreState transforms
│   ├── machine.qnt       the composed machine: consts, init, 21 actions, EVIDENCE;
│   │                     `lastVerbs` records the §2 verb keys each action emits
│   │                     through the ioctl path, checked by main.qnt `IOCTL_OK`
│   ├── ioctl_policy.qnt  generated (never hand-edited): the /dev/dprc.N verb
│   │                     whitelist as `VERB_OK`, written by helpers/mc-ioctl-policy.py
│   └── invariants.qnt    phase-2 state invariants under baseline ids; §6 law map
├── families/             16 per-family FamilyParams records; laws as data,
│                         no family forks the lifecycle logic; params.qnt
│                         is the corpus-wide ALL_PARAMS table. One module per
│                         file, named after it (ADR-0019): <fam>.qnt is the
│                         vocabulary, <fam>_lifecycle.qnt the machine.
│                         dprc_lifecycle.qnt and dpni_lifecycle.qnt are grown
│                         lifecycle twins (dpni_lifecycle: the dpni
│                         create-option surface and its named invariants;
│                         dpni_scenario.qnt, dpni_rebuild.qnt beside it) —
│                         model-first sums the typestate changes mirror.
│                         pool_lifecycle.qnt is the const-parameterized P3
│                         allocator-custody+convergence substrate (one machine
│                         over a single FAMILY); dpbp/dpmcp/dpcon_lifecycle.qnt
│                         each hold a thin <fam>_lifecycle instantiating it, and
│                         dpio_lifecycle.qnt holds a standalone dpio_lifecycle
│                         (unpooled seats + probe-time dpmcp draw), the ADR-0019
│                         focused-machine tier. dpdmux_scenario.qnt holds the
│                         refused dpdmux edge connects over the core machine,
│                         each announcing why it is refused
│                         (bead dpaa2-controlplane-t799.8.8)
├── helpers/              source-derived generators: mc-ioctl-policy.py writes
│                         core/ioctl_policy.qnt and docs/baseline/mc-ioctl-policy.md
│                         from the reference kernel whitelist; intent-inventory.py
│                         writes intent/inventory.qnt from the board snapshot
│                         (both byte-identical on rerun); intent-pairing.py
│                         fails the typecheck rung on an unpaired scenario
├── intent/               change #3: the intent compiler as a model
│   ├── types.qnt         the intent vocabulary and the inventory as types (D1/D2; restool-baseline, ADR-0002)
│   ├── inventory.qnt     the reference offer, generated from the board snapshot
│   ├── derive.qnt        the pure derivation intent+inventory -> plan (D3/D4/D6; ADR-0002, ADR-0003, ADR-0004)
│   ├── refuse.qnt        the refusal half, so compile() is total (D5; ADR-0003)
│   ├── invariants.qnt    named plan/compile invariants, ids INTENT_I* (D6; ADR-0004)
│   ├── alphabet.qnt      the finite intent alphabet as a machine — the
│   │                     simulate/verify target (intentInvariants, compileLaws)
│   ├── observed.qnt      identity-across-time value machinery (ADR-0015 §8–12):
│   │                     ObservedBoard, the compiled construct-object, apply, and
│   │                     the decision-12 disruption classing (task 6.4)
│   ├── match.qnt         the identity ladder as a pure two-pass relation
│   │                     (anchor-first, label-second) plus the four laws it owes:
│   │                     frameLaw, renameSelfNeutralizes, convergeIdempotent,
│   │                     swapCorrect, with directed runs (task 6.4)
│   ├── edits.qnt         the bounded edit alphabet (Add/Remove/Rename/Swap/
│   │                     ConfigEdit + drift) as a perturb/converge machine —
│   │                     identityLaws over every synced state (task 6.4)
│   ├── main.qnt          the directed *Test runs (tasks 1.2–1.4)
│   └── scenarios/        each <name>.qnt sits beside a <name>.toml (task 2.1);
│                         intent-pairing.py fails the ladder on an orphan
├── retro/                reconciler dpni↔dpmac retro-model: directed
│                         runs mirroring the RestoolMc recipe, epoched
│                         by the reconciler's observation points
├── board/                one directory per phase-5 suite, holding its
│                         scenario module (the restricted step set the
│                         suite is generated from), frozen trace and
│                         generated suite; RECOVERY-VERIFIED marker
│                         lands here when task 5.1 passes
├── traces/               committed frozen ITF traces: families/dprc and
│                         families/dpni (family + board suites) and retro/
│                         (the reconciler retro runs)
├── main.qnt              instantiation of machine with all 16 families;
│                         directed *Test runs
├── COVERAGE.md           the invariant coverage ledger (design D9; ADR-0006)
└── README.md             this file
```

View modules are pure (functions over `CoreState`); state and actions
live only in `machine.qnt`. Every action has two forms sharing one set
of guards: `<name>At(args)` for directed runs and the ITF replayer, and
a nondet wrapper for random simulation — refusal semantics can never
drift between the two.

## Running

The validation is wired as pnpm scripts (task 3.3; the CI job `model-validation`
runs the same rungs in the same order):

Each rung now covers the intent corpus alongside core + retro: typecheck
adds `intent/main.qnt` and `intent/alphabet.qnt` plus the scenario pairing
check, test adds the `intent/main.qnt` directed runs, and simulate adds the
`intent/alphabet.qnt` sweep under `intentInvariants`. Verify is core-only
today — the intent marked subset is Apalache-blocked (rung 4 above).

```sh
pnpm model:typecheck   # rung 1: core + retro + intent + scenario pairing
pnpm model:test        # rung 2a: directed runs — lifecycle, refusals, retro, intent
pnpm model:simulate    # rung 2b: random exploration — stateInvariants + intentInvariants
pnpm model:replay      # rung 3: frozen ITF traces vs the reconciler (cargo)
pnpm model:verify      # rung 4: Apalache on the core marked subset (~7 min; JVM)
pnpm model:validation  # all of the above, cheapest first, stop on failure

pnpm model:freeze      # regenerate models/traces/retro/ from the retro runs
                       # (families/dprc, families/dpni via model:freeze-dprc/-dpni)

# the intent corpus's own directed runs
pnpm exec quint test models/intent/main.qnt --main=intent_main

# poke at the machine interactively
pnpm exec quint repl
>>> .load models/main.qnt
```

`model:freeze` rewrites the committed traces; the replayer's epoch
tables (`crates/dpaa2-verify/tests/retro_replay.rs`) transcribe the
observation points documented in `retro/reconciler.qnt`, so a trace
whose shape changed fails `model:replay` loudly — update both together.

`quint test` only picks up `run` definitions whose names match `Test` —
name directed runs `<what>Test`.

## Adding to the model

**A family behavior (parameter-expressible)** — edit the family's record
in `families/<fam>.qnt`. Values must carry their anchor as a comment
(`DPIO-I1`, `§3 census`, …); if the claim is new, it goes into the
family baseline doc first — the model never introduces ground truth.

**A transition** — add the pure transform to the owning view module in
`core/`, then the guarded `<name>At` action plus nondet wrapper in
`machine.qnt`, add it to `step`, and give it an `EVIDENCE` entry. Extend
a `main.qnt` directed run (or add a `…Test`) so the new guard is pinned
in both the admitted and the refused direction.

**An invariant** — encode it under its baseline id so ledger, docs, and
model never drift. A machine-enforced state predicate goes into
`core/invariants.qnt` and the `stateInvariants` conjunction in
`main.qnt`; an action-guard property or Breaking absence-of-assumption
witness goes in as a directed `<ID>Test` run (Breaking = the *absence*
of the convenient assumption plus a property that would catch code
relying on it). List it in the owning model's header; mark it there if
Apalache should check it symbolically (and record any TLA+ escalation
in the same header). Add its row to `COVERAGE.md`. NB: a failed action
leaves the state unset in the simulator, so a `.fail()` step must be
the last step of its run — split refusal and continuation into sibling
runs off a shared prefix run.

**A discovered divergence (board evidence)** — amend the model and the
owning baseline document in the same change (ADR-0002 §2), freeze a
reproducing ITF trace into `traces/families/<f>/` (or `traces/retro/`),
and settle the ledger row.
