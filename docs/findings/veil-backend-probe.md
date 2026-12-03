# Veil backend probe (quint 0.35.0)

Bead: dpaa2-controlplane-uf1. Date: 2026-11-27. Phase reached: B, ladder entry only.
The user approved the bootstrap fetch and the five-site dpdmux `all {}` rewrite,
which is in the worktree only and not committed. All three targets fail before any
state is explored. The Lean embedding of quint's spec rejects each of our models.
So no veil verdict exists on any invariant at any bound, and no counterexample or
CTI was produced.

## 1. Toolchain

| Item | Value |
|---|---|
| quint (probe) | 0.35.0, `tmp/veil-toolchain/node_modules/.bin/quint` (QV) |
| quint (repo pin) | 0.32.0 via `pnpm exec`, not touched |
| elan / lean | `/home/caguado/.elan/bin` on PATH for every veil run; Lean v4.35.0 was already installed |
| Veil workspace | `~/.quint/veil/workspace-1f711585ad60c8a2`, 2.0G after bootstrap |
| Veil pinned by quint | verse-lab/veil 57447722 (2026-11-07) |
| Local Veil checkout | `/workspace/dev/lean/src/veil` at b1128cc, not used (quint has no knob for it) |

`QV verify --help` (log `tmp/veil-probe/00-verify-help.log`) offers `--backend veil`
with these modes:

- the default compiled explicit-state checker
- `--inductive-invariant` (Veil SMT/cvc5)
- `--symbolic` (bounded SMT)
- `--synthesize-invariant` (`#updr`)
- `--proofs` with `--trust-smt`
- `--state-constraints`

### Bootstrap and fetch surface (code reading)

Sources:

- `tmp/veil-toolchain/node_modules/@informalsystems/quint/dist/src/veil.js`
  (`ensureVeil`, `veilStatus`, `workspaceDir`, `findElan`, `installElan`, `run`)
- `.../dist/src/config.js` (`quintConfigDir`, `veilDir`)
- the shipped Lean project in `.../dist/src/lean/`

- (a) The Lean project lives in `$QUINT_HOME/veil/workspace-<digest>`, with
  `QUINT_HOME` defaulting to `~/.quint`. The digest covers the lakefile,
  lean-toolchain and manifest. Compiled checkers go to
  `<workspace>/.lake/quint_checkers/<key>`, each about 100 MB, and the 4 most
  recent are kept. The spec JSON goes to `$TMPDIR/quint-veil-*`.
- (b) The first run runs `lake build Quint`. Lake git-clones Veil plus 11 pinned
  dependencies: proofwidgets, aesop, batteries, Lentil, Lasso, VerifiedHAMT, Loom,
  lean-smt `v4.35.0-veil-no-mathlib`, Qq, lean-cvc5 and lean-auto. There is no
  mathlib. The code requires git, curl, npm and unzip to be on PATH.
- (c) The only env vars are `QUINT_HOME` and `QUINT_LEAN_DIR`. The second replaces
  the shipped Lean sources. Nothing points the backend at an existing Veil checkout
  or Lake project.
- (d) An elan on `PATH` is used as-is. Only when none is found does quint download
  elan v4.2.4 into `$QUINT_HOME/veil/elan`.

### Observed bootstrap (approved fetch)

Log: `tmp/veil-probe/05-veil-bootstrap.log`, run with `--verbosity=4`.

- The log shows git fetches of the 12 repos named in (b), each "fetching revision …
  from https://github.com/…".
- One Lake cloud-release fetch failed: "failed to fetch GitHub release", which led
  to "building from source".
- The log has no visible cvc5 zip or npm download line. The widget JS still built
  (`veil/widgetJsAll`).
- Lean was not downloaded, because the elan on PATH was reused.
- The build took 1293 Lake jobs and succeeded.
- Total wall time was 2:40.90, and that includes the first dpbp check attempt.
- Max RSS was 1.63 GB.
- The resulting `~/.quint/veil` is 2.0G.
- Nothing else touched the network afterwards. Every later run reused the
  workspace.

## 2. dpdmux rewrite (approved, worktree only)

Diff: `tmp/veil-probe/dpdmux-all-rewrite.diff`. It changes 10 lines (+10/-10) in
`models/families/dpdmux.qnt`. Five actions change from
`world.demux != Absent and match world.demux {` to
`all { world.demux != Absent, match world.demux {`, and their closing `    }` becomes
`    } }`. The actions are `destroyAt`, `evbBindAt`, `judgeDriftAt`,
`priorOwnerWritesSkipMask` and `ownerSetsDefaultIf`. That fix alone cleared all 10
errors: the five QNT200 `and` errors, the four `do*` wrapper errors, and the
QNT000.

Gates (all exit 0):

| Gate | Log |
|---|---|
| 0.32.0 `typecheck dpdmux.qnt` | `tmp/veil-probe/06a-gate-q032-typecheck-dpdmux.log` |
| 0.32.0 `test dpdmux.qnt --main=dpdmux_lifecycle`: 13 passing | `tmp/veil-probe/06b-gate-q032-test-dpdmux.log` |
| 0.32.0 `run … --invariant=stateInvariants --max-steps=20 --max-samples=200`: "[ok] No violation found" | `tmp/veil-probe/06c-gate-q032-run-dpdmux.log` |
| 0.32.0 `typecheck main.qnt` | `tmp/veil-probe/06d-gate-q032-typecheck-main.log` |
| 0.35.0 typecheck of dpdmux, main, intent/alphabet and dpbp: 0 errors each | `tmp/veil-probe/07-gate-q035-typecheck-*.log` |

The pre-fix 0.35.0 failures are in `tmp/veil-probe/01..03-typecheck-*.log`.

## 3. Per-target table (Phase B)

Every veil run used the prefix `PATH=/home/caguado/.elan/bin:$PATH /usr/bin/time -v timeout 900`,
then `QV verify … --backend=veil --verbosity=4`. RSS is GNU time's max RSS, which is
the largest single waited process, normally the `lake lean` elaboration.

| Target | Exact args | Verdict | Wall | Max RSS | Trust base | Log |
|---|---|---|---|---|---|---|
| A main, depth 1 | `models/main.qnt --main=main --invariant=stateInvariants --max-steps=1` | ENCODING REJECTION (Lean elaboration; "Veil could not build a model checker") | 0:18 | 1.68 GB | none (no check ran) | `tmp/veil-probe/10-A-main-d1.log` |
| A main, inductive | `models/main.qnt --main=main --inductive-invariant=stateInvariants` | ENCODING REJECTION ("assigning a value of a different shape to s is not supported") | 0:10 | 1.47 GB | none (would be cvc5-trusted) | `tmp/veil-probe/11-A-main-inductive.log` |
| A depth 8 / 20 | | NOT RUN (depth 1 rejected) | | | | |
| B dpbp, depth 1 | `models/families/dpbp.qnt --main=dpbp_lifecycle --invariant=stateInvariants --max-steps=1` | ENCODING REJECTION (same class as A) | 0:11 | 1.54 GB | none | `tmp/veil-probe/20-B-dpbp-d1.log` (also the tail of 05) |
| B dpbp, inductive | `… --inductive-invariant=stateInvariants` | ENCODING REJECTION (same as A inductive) | 0:07 | 1.39 GB | none | `tmp/veil-probe/21-B-dpbp-inductive.log` |
| B depth 8 / 20 | | NOT RUN | | | | |
| C alphabet compileLaws, depth 1 | `models/intent/alphabet.qnt --main=intent_alphabet --invariant=compileLaws --max-steps=1` | ENCODING REJECTION (89 Lean errors) | 1:00 | 2.39 GB | none | `tmp/veil-probe/30-C-alphabet-compileLaws-d1.log` |
| C feasibleAgainstCeilings singly | `… --invariant='feasibleAgainstCeilings(intent, REF_INVENTORY)' --max-steps=1` | ENCODING REJECTION (same 89 errors) | 0:43 | 2.42 GB | none | `tmp/veil-probe/31-C-alphabet-feasible-d1.log` |

The other two components (companionCountsByRegime and isolatedContainerPrivate) were
not run singly. The single-component run gives the same 89 errors, all in the
module's derive/refuse definitions, so the rejection does not depend on which
invariant is asked for.

## 4. Findings

### F1. 0.35.0 regression, fixed in the worktree

0.35.0 forbids an action as an argument of `and` inside actions. This broke all
targets through `families/params.qnt` → `dpdmux.qnt`. The five-site `all {}` rewrite
fixes it, and the repo pin stays green (section 2). Any 0.35.0 adoption needs this
diff.

### F2. Embedding defect: same-named types from different modules collide (Targets A, B)

`core/types.qnt` defines the record
`type ContainerState = { icid, perms, locked }`, used by `CoreState.dprcs`.
`families/dprc.qnt` defines the sum
`type ContainerState = Declared | Created | … | Destroyed`. quint keeps them apart by
module, and typecheck passes. The Lean embedding resolves `dprcs`'s values to the
sum type:

    error(lean.invalidField): Invalid field `locked`: The environment does not contain `dpbp_lifecycle.Sum_Declared_Created_Populated_Plugged_Locked_Emptied_Destroyed.locked`
    ...
      { icid := s_2331.nextHw, locked := false, perms := ... }
    has type
      ContainerState
    but is expected to have type
      Sum_Declared_Created_Populated_Plugged_Locked_Emptied_Destroyed

This cascades into the failures of `initializer`, `createContainerAt` and
`setLockedAt_*`, then "no `after_init` block", then "Veil could not build a model
checker for the spec". This is a quint-side embedding defect: the program accepts
a type-correct Quint spec and then rejects it. A rename in either model would likely
avoid it, but no rename was made because it was not approved.

Note (2026-12-03): the core record is now named `DprcAttributes` (bead
dpaa2-controlplane-1if), so the name collision described above no longer exists in
the models. Whether the Lean embedding now gets past F2 is untested until the Veil
re-probe; the text above stays as the record of what was measured.

### F3. Embedding defect: nominal record and sum types (Target C)

The intent tree hits a different class of failure. The embedding mints distinct
Lean structures for record literals (`Rec_cfg1`, `Rec_cfg2` and `Rec_cfg3` against
`Rec_cfg`; `Rec_attributes_container_key_provenance1` against `PlannedObject`) and
then fails to unify them:

    { cfg := «intent_derive::dpseciCfg» k.flows }
    has type
      Rec_cfg1
    but is expected to have type
      Rec_cfg
    in the application
      Attributes.DpseciAttrs { cfg := «intent_derive::dpseciCfg» k.flows }

Two refusal-reason sum types also get conflated in `Compiled.Refused rs`: the
tenant/fabric reasons are expected to be the queue/priority reasons. The run ends
with 89 errors and "Veil could not build a model checker". This is not the Apalache
heap wall: translation plus elaboration finished in about 1 min at 2.4 GB RSS. But
it never reaches a checker, so the headline question (can `compileLaws` be checked)
is still unanswered.

### F4. The SMT path rejects whole-record state assignment

`--inductive-invariant` stops at its first phase with
`quint_module: assigning a value of a different shape to s is not supported`. Our
machines update one record-typed state variable whole (`s' = …`, `world' = world.with(…)`).
This is a shape limit of the SMT encoding. It is not a CTI.

### F5. Trust base, from the help text

- The default mode is a compiled explicit-state checker.
- `--inductive-invariant` and `--symbolic` trust cvc5.
- Only `--proofs` without `--trust-smt` is Lean-kernel-checked on the standard
  axioms. Veil itself trusts SMT by default.

No verdict of any kind was produced here, so none of these trust bases applies to
any result in this probe.

### F6. pnpm side effects (process)

- The approved `pnpm --dir tmp/veil-toolchain add` resolved against the repo
  workspace root. It edited `pnpm-lock.yaml` and `pnpm-workspace.yaml`, which were
  reverted. The diff is in `tmp/veil-probe/pnpm-side-effect.diff`.
- A later `pnpm exec` ran a local pre-run install ("Packages: -1", no fetch).
- Use `--ignore-workspace` next time.

### Blog-post divergence

The help text claims "downloads and builds on first use" works, and that held:
setup took 2:40 here. On real multi-module specs, though, the embedding rejects
type-correct Quint (F2, F3), so the backend did not run end to end on any of our
models.

## 5. Go / no-go for a Veil rung in ADR-0002

Verdict: **no-go.** Re-probe when quint fixes F2 and F3, or after a deliberate
model-side rename experiment for F2 (needs approval).

For:

1. Setup is cheap and bounded: 2:40 and 2.0G, it reuses an elan already on PATH,
   and it needs no mathlib.
2. Intent-tree encoding cost is small. The Lean side reaches elaboration on
   `compileLaws` in about 1 min at 2.4 GB, where Apalache's InlinePass OOMed at
   about 50 GB. The wall here is correctness, not scale.
3. Kernel-checked proofs and `#updr` synthesis are on offer once a spec embeds.

Against (strongest): no target embeds. The model checker rejects all three targets
on quint-side embedding defects, and the SMT path rejects our whole-record state
style. A rung today would verify nothing.

## 6. Open questions

- Is F2 a known quint issue (module-qualified type names in the Lean embedding)?
  Would renaming dprc's `ContainerState` phase type unblock A and B?
- Is F3 fixable upstream, or does the intent tree need `type` aliases on every
  record literal site?
- F4: does Veil's SMT mode need state split into several fields? That would mean
  a deep restructure of `machine.qnt`, so it is unlikely to be worth it.
- Depth 8/20 and the cost of the compiled checker stay unmeasured until something
  embeds.

## 7. Repo-side fix program

The probe doubles as evidence for three model-hygiene items that stand on their
own merits, backend or no backend. Each carries this probe as a data point:

- **dpaa2-controlplane-irx** — split family param/type vocabulary into leaf
  modules. `families/params.qnt:10-24` star-imports all 14 family machines to
  read one `<family>Params` each, and the intent layer inherits that closure
  through `derive`/`refuse`. Data points here: one dpdmux break cascaded into
  every target (F1), and every backend that flattens carries the union of all
  machines into every check.
- **dpaa2-controlplane-1if** — rename dprc's `ContainerState` lifecycle sum.
  The name collision with the `core/types.qnt:76` record is what F2 trips over,
  and it is the second name-flattening consumer bitten (the verify-path
  flattener era was the first). Constructors stay unchanged, so frozen ITF
  traces stay valid.
- **dpaa2-controlplane-yvc** — restructure `compileLaws` to bind one compile per
  law (the alternative gqf.26 named when the gap was sealed). Data point here:
  the Lean side elaborates the entire intent tree in ~1 min at 2.4 GB (F3 table
  rows), so the Apalache 50 GB wall is re-inlining at use sites, not the
  tower's intrinsic size. The symbolic verdict for INTENT_I7/I8/I9 stays open
  until this lands or upstream fixes F3.

What the probe is explicitly NOT evidence for: splitting the per-module `world`
record into many state variables to satisfy F4. The frozen ITF corpus and the
`dpaa2-verify` replayer project these exact state shapes; the cost is re-earning
board evidence, and no backend has yet demonstrated a payoff that prices that in.

## 8. Upstream issue drafts (quint-co/quint)

Filed from this doc per the quint-update precedent. Environment for all three:
quint 0.35.0 (npm), `--backend=veil`, Veil pinned verse-lab/veil@5744772,
Lean 4.35.0 via pre-existing elan, Linux aarch64-adjacent x86_64 host. Each
repro sketch is minimal and UNVERIFIED — re-run it before filing.

### Draft 1 (F2): Lean embedding resolves same-named types from different modules to one type

**Title:** veil backend: type-correct spec rejected — same-named types from
different modules collide in the Lean embedding

Two modules each define a type named `T` — one a record, one a sum. Quint
namespaces them and `typecheck` passes, but the Lean embedding resolves values
of the record type to the sum type and elaboration fails with
`Invalid field ... The environment does not contain Sum_....<field>` and
`has type ContainerState but is expected to have type Sum_...` (verbatim in our
log; see §F2). Ends with "Veil could not build a model checker for the spec".

Repro sketch: module `a` with `type T = { x: int }` and a state variable of
type `T`; module `b` with `type T = A | B`; a main module importing both and
updating the record variable. `quint verify --backend=veil --max-steps=1`.

Expected: module-qualified (or uniquely mangled) type names in the embedding.

### Draft 2 (F3): embedding mints distinct nominal structures for equal record types and cannot unify them

**Title:** veil backend: structural record types nominalized inconsistently —
`Rec_cfgN` vs `Rec_cfg` application type mismatches

On a larger spec (a pure compiler over records and sums), the embedding mints
`Rec_cfg1`/`Rec_cfg2`/`Rec_cfg3` alongside `Rec_cfg` for structurally equal
record literals and fails 89 elaborations with application type mismatches,
e.g. `{ cfg := ... } has type Rec_cfg1 but is expected to have type Rec_cfg`
(verbatim §F3); two distinct sum types are likewise conflated in one
constructor application. Quint's own typechecker accepts the spec; the same
spec's translation+elaboration completes in ~1 min at 2.4 GB, so this is a
unification defect, not scale.

Repro sketch: two functions in different modules each returning the same
record shape `{ cfg: int }`, both results passed to one constructor
`C({ cfg: int })`. Expected: hash-consed/structural nominalization so equal
record types map to one Lean structure.

### Draft 3 (F4): SMT/inductive path rejects whole-record state assignment

**Title:** veil backend --inductive-invariant: "assigning a value of a
different shape to s is not supported" for record-typed state variables

A single state variable holding a record, updated whole
(`s' = { ...record literal... }` or `s' = s.with("field", v)`) — the standard
Quint idiom for machine state — is rejected by the inductive/SMT path before
any solving (verbatim error above, §F4). Ask: support record-typed state
variables in the SMT encoding (projecting fields to per-field SMT variables),
or document the limitation and its intended workaround; today it excludes any
spec in the one-state-record style from `--inductive-invariant` and
`--symbolic`.
