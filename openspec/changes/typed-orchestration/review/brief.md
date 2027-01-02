# Review brief: typed-orchestration

Slug: `typed-orchestration` (epic bead `dpaa2-controlplane-q11a`, seed
bead `dpaa2-controlplane-4g87`, roadmap row 22, review bead `q11a.10` =
tasks.md 9.1). Branch `refactor/typed-orchestration`. Reviewed span: the
8 commits above `main`, every one carrying the `Change:
typed-orchestration` trailer, from 'docs(spec): typed-orchestration is
proposed' to 'refactor(tools): the engine is passes that ask the run for
verbs'. Commits are named by title: the stack is unsealed and its ids
move. Tasks 1.1 to 7.1 are ticked; 8.1 to 8.3 (label before plug) are
HELD for the user and 9.1 is this review. Nothing is pushed.

This was a fast attempt: seven stages written by agents from short
briefs, each sealed by an independent gate, with defaults the main loop
took and the user has not ruled. The review is where it converges. The
user's three orders for this review, verbatim in substance:

- **(A)** every note made to revisit while the stages completed is
  judged (the NOTES list below);
- **(B)** the refactor must complete the phase-out of `engine.rs` with
  the same promises and guarantees the implementation gave, closing the
  software gaps;
- **(C)** code coherence and reduction are evaluated, with concrete
  places for more consolidation in this architecture.

Net churn over the span: 150 files, +9,863/−5,028. Under `crates/*/src`:
dpaa2-api +1,183/−246 (NEW `families/verbs.rs`, 668 lines; the act type;
the stopped-create error; the partial journal row); dpaa2-mc +334/−2,809
(the composite helpers deleted; `pool.rs` and `populate.rs` moved out);
dpaa2-tools +7,391/−3,726 (`engine.rs`, 6,908 lines of which tests from
line 3,127, is deleted; NEW `orchestration/passes/` of ten files, 7,504
lines, of which `mod.rs` is 4,389 with its tests module from line 172;
NEW `orchestration/run.rs`, 346 lines; `orchestration/pool.rs` 727 and
`population.rs` 1,612 moved in); dpaa2-cli +265/−225; dpaa2-verify
+4/−3. `scripts/checks/typed-verbs.sh` is NEW (153 lines, three
detectors, enforcing). Two `.qnt` comment lines changed; no model
statement changed.

Mechanical lint findings are NOT the target.

## Grounding facts (verified 2027-01-02 at the tip named above)

- The tree to review is the linked worktree of the branch. The main
  checkout holds `main`, so the deleted `crates/dpaa2-tools/src/engine.rs`
  and the pre-move `crates/dpaa2-mc/src/{pool,populate}.rs` are readable
  there for comparison. Each pass prompt names both roots; no report
  prints either.
- Rulings that bind (seed bead 4g87, notes 'GRILLING' and after; the
  change's `attempt-plan.md`): the vocabulary (act, verb, mutation,
  pass, pipeline, contract, backend); an act changes the board at most
  once; a verb is a pure typestate in dpaa2-api `families/`, no IO,
  stated once; a verb forbids only an order the MC or kernel refuses or
  the next read could not recognise; the reconciler does not gain the
  mutation's reads or checks; one journal row per verb, a completed row
  identical to before, a partial row for a verb stopped after an act
  landed; ONE change, not split; the guard is the existing tests and
  records; label before plug is the ONLY behaviour change and it is
  stage 8.
- **Deliberate decisions that findings must not "fix":**
  1. Option c (user, at stage 6): the ten sequence methods stay on
     `McControl` as thin methods that issue their row on the backend's
     own route; the run is their only caller; the spec requirement reads
     'The run is the only caller of a verb'. A finding may say what
     would let them move later, as consolidation; it may not call their
     presence a defect.
  2. Legacy rows (create, plug, label) exist beside the ruled rows
     until stage 8. Their existence is not a finding. A legacy row with
     no caller, or a ruled row issued by the reconciler, is.
  3. No `.qnt` statement changes in stages 1 to 7. The two model
     additions (a labelled, unplugged object and its repair; a
     per-family verb list for the O2 equality test) are known and not
     written. A finding that needs a third model change is surfaced for
     the user, not proposed as a fix.
  4. No new golden wire record; no split into several changes; no
     sealing; no board sitting in this review.
  5. Inherited items stay on the seed and are out: the dpni probe
     failure in a kernel-bound child, `PairEnd`, the holder carried by
     the run, `created_standing`.
  6. All protected decisions of prior epic reviews bind as before (see
     the object-mutations brief under `openspec/changes/archive/`).
- **NOT protected:** defaults D1 to D13 of `attempt-plan.md`. They are
  the main loop's, not the user's. Each leaves the review with a
  recommendation: keep, or overturn with what that costs.
- **NOTES made while the stages completed.** Each is CONFIRMED, located
  (file:line) and given a disposition. "Noted" is not a disposition.
  (N1) `orchestration/passes/mod.rs` is 4,389 lines because the 65
       engine tests moved into it whole.
  (N2) `Run` exposes its backend (`run.mc()`, `run.kernel()`), and the
       passes make 12 direct destroy, unbind and bind calls that are in
       no verb row (default D2). Judge whether the detector sees them
       and whether 'only caller' holds in fact.
  (N3) Stage 7 added five create rows no stage named: dpci, dpdcei,
       dpdmai, dprtc, dpdbg.
  (N4) Restool `create_dpni_in` naming the shim's own root no longer
       sends `--container`. No test pins it.
  (N5) An unparseable create output on restool's dpni, dpsw and dpdmux
       creates now fails with a different error text.
  (N6) The dispatch dpio create now sends an explicit default shape
       where it sent none. Shown equal by reading
       `portal_backend.rs`, not by a captured frame.
  (N7) The portal connect is not a verb: one session, assign then
       connect, in the portal's own method. O2 is not met there.
  (N8) Stage 5 changed one line in three order-pinning test fixtures
       (the path of the moved default dpio configuration). The bar said
       'unmodified'.
  (N9) Stage 6 added forwarding impls so a borrowed backend is a
       backend (`McControl`, `KernelControl`, `WireControl`, `WireRead`
       for `&B`).
  (N10) A `Recording` layer opened with no root refuses a plain connect
        with a configuration error.
  (N11) Stage 3 changed three tests to arm a fault switch after the
        create instead of at construction (one in the fake, one each in
        the dpsw and dpdmux mutations). Judge whether each still tests
        what its name says and whether the switch has one meaning.
  (N12) Three board-suite files had a comment repointed to a moved path
        (`models/board/V-DPDMUX-4`, `V-MVP-1`, `V-ROLLBACK-1`). Judge
        against the rule that a banked record is not edited.
  (N13) The `dpio.qnt` comment now cites the file where the child arm
        dispatches; the function it names is defined in dpaa2-api
        `plan/populate.rs`.
  (N14) dpaa2-tools keeps its product dependency on dpaa2-mc for
        `probe::observe_bind_probe` (default D10 not met).
  (N15) The test name `a_plain_connect_journals_the_backend_root` no
        longer says what the test shows.
  (N16) `passes/mod.rs` still holds an unanchored reference '(D5 row
        8)' carried from `engine.rs`.
  (N17) The detectors' patterns were narrowed at stage 7 by the agent
        that had to pass them. Judge each pattern for a hole.
  (N18) Stage 1's test-only proof that the fake carries a row, and the
        ruled rows for dpmcp, dpcon and dpseci, had no caller at stage
        2. Confirm each row has a product caller now or name it dead.
- Gates recorded green at the last commit: `quality-floor.sh`
  (detectors enforcing at 0 hits), pre-commit lints, strict openspec
  validate. `dpseci.qnt`, `dpio.qnt` and `main.qnt` typecheck. Pass 1
  re-runs the offline set.
- Out of scope: board suites (offline only); push policy; the untracked
  `models/helpers/__pycache__/` and the ignored `node_modules` of the
  worktree; `quint verify` (never run: it downloads Apalache); running
  `pnpm` in the worktree; stage 8's content.

## Passes

### Pass 1 — Residue, measures, and verify re-run
Agent: Explore (medium). Budget ~50k. Runs first and feeds the others.
In the reviewed tree, with `CARGO_INCREMENTAL=0` and `RESTOOL_PATH` set
to the restool source tree the prompt names, re-run
`scripts/checks/quality-floor.sh` end to end, tee its output once under
`target/gate-logs/`, and record headline counts (name any non-green
lane, and whether the rustdoc 'redundant explicit link target' warnings
exist on `main` too). Validate the change strictly with the main
checkout's openspec binary run from the reviewed tree. Never run `pnpm`
or `quint verify`. Sweep change-touched files for `todo!`,
`unimplemented!`, `dbg!`, `#[allow(dead_code)]`, `#[expect(dead_code)]`,
`#[ignore]`, commented-out code, `ponytail:` marks, and any live path
still naming `engine.rs`, `dpaa2-mc` `pool.rs` or `populate.rs`.
**Measures for order (C), as numbers:** product lines and test lines,
before and after, for (i) `engine.rs` against `orchestration/passes/`,
(ii) dpaa2-mc `dispatch.rs`, `restool.rs`, `wire.rs`, (iii) dpaa2-api
`contract/`, (iv) the whole of each crate's `src`; the count of
`McControl` methods before and after; the count of verb rows (ruled,
legacy, callers of each); the count of functions in `passes/` against
`engine.rs` (198 there) and any function present on one side only.
Locate notes N1, N12, N14, N15, N16, N18 and classify each.

### Pass 2 — The engine's guarantees, function by function
Agent: software-architect. Budget ~120k. After Pass 1, in parallel with
3, 4 and 5. Scope: `main`'s `crates/dpaa2-tools/src/engine.rs` against
`crates/dpaa2-tools/src/orchestration/{passes/,run.rs,pipeline.rs,
pool.rs,population.rs}` and the mutations in `orchestration/mutation/`.
This pass answers order (B). Mandates:
(a) **Function map:** every function of the old engine (public and
private) is mapped to where its logic lives now: same body, changed
body (say how), or gone (say what replaced it). A function with no
home, and a new function with no ancestor, are findings.
(b) **Guarantees:** for each pass, state whether it still holds, with
the evidence line: the order of board changes; idempotence (a second
run on its own output changes nothing); level-triggered convergence
from the board read, no persisted state; each refusal and its error;
the journal row each change writes and that rollback reverses it; the
admission and budget judgments; readiness waits; link, heal and prune
behaviour; the outcome and drift-cause values the frontend maps.
(c) **Self-application (project CLAUDE.md rule 6):** each judgment the
engine rendered still ships its fixpoint test and its twin-side
re-derivation in replay; name the test for each or the one missing.
The stopped-create error and the partial journal row are new
judgments of this change: say whether each has its checks.
(d) **Reads:** the reconciler gained none of the mutation's reads or
checks, and lost none of its own. Count the backend reads per pass on
both sides where the code allows.
(e) **The run:** built once, private fields, one constructor; no code
path reads the root from a backend; no function takes a bare root
beside a run; the pipeline's recording form is the only journal
writer. Judge N2, N9 and N10.
(f) **Software gaps:** anything the old engine did that no pass does,
anything done twice now, and any place a pass reaches around the run.

### Pass 3 — Coherence, reduction and consolidation
Agent: software-architect. Budget ~100k. After Pass 1, in parallel with
2, 4 and 5. Scope: `crates/dpaa2-api/src/families/verbs.rs`,
`crates/dpaa2-api/src/contract/`, the dpaa2-mc delta,
`crates/dpaa2-tools/src/orchestration/`, `scripts/checks/typed-verbs.sh`.
This pass answers order (C). Mandates:
(a) **One statement per order (O1, O2):** each family action's order
is stated in exactly one row; name any second statement of an order
(in a backend, the fake, a pass, a mutation, a test helper that
re-derives it), citing both sites.
(b) **The verb is pure:** no IO, no read, no judgment in `verbs.rs`;
the typestate refuses a wrong order at compile time for every row, not
only the witnessed one; an operand-conditional act cannot be skipped
by a caller that should send it. Judge the macro: one row form, or
several forms grown by stage.
(c) **Two drivers of one row:** the mutation drives a row act by act
with its checks (`run.carry`), a pass asks the run for the whole verb.
Name every place the two differ in what they send, and whether one
driver with a check hook would serve both.
(d) **The contract after the change:** classify the `McControl`
methods (reads, single changes, the ten row issuers) and judge whether
the ten are now uniform enough to be generated from the rows. Judge
`WireControl` against `McControl` for overlap. Judge N3, N7, N9, N17.
(e) **Reduction, from Pass 1's numbers:** say plainly whether product
code and variance went down, and where it went up and why (for
example formatting around the run, the moved tests).
(f) **Consolidation list:** concrete, ranked candidates, each with
both sites, the fold mechanism, what it deletes, and its risk. Look at
least at: legacy and ruled rows after stage 8; the ten thin methods;
`Acting` and `Recording` wrappers against the run; `pool.rs` and
`population.rs` against `passes/`; the fake's creates against the
rows; per-family mutation files against the row table; the detectors
against what the types already forbid.
(g) **Layout (N1):** a split of `passes/mod.rs` and its tests that
mirrors the existing tree, no long flat folder.

### Pass 4 — Spec, documents and defaults
Agent: spec-align. Budget ~80k. After Pass 1, in parallel with 2, 3 and
5. Scope: `openspec/changes/typed-orchestration/{proposal,design,tasks,
attempt-plan}.md` and the two delta spec files against shipped code;
`docs/architecture.md`; `CONTEXT.md` section 'Library layers'; the
crate lines of CLAUDE.md; ADR-0010 and ADR-0018 where the change
touches what they say. Mandates:
(a) For every scenario of the six ADDED requirements of `typed-verbs`
and the MODIFIED requirement of `rollback`, name its executing check
and confirm it exists. A scenario that belongs to stage 8 is marked
held, not missing.
(b) Outcomes O1 to O6: for each, its done-when check from the proposal
and whether it is met, met in part (say which part), or held.
(c) Every sentence of proposal, design, tasks and `docs/architecture.md`
that states something the code does not do (the ten sequences as
methods of the run is the known one; find the rest).
(d) **Defaults D1 to D13:** for each, what it cost or broke in the
code, and a recommendation to keep or overturn.
(e) Archive readiness of the deltas: the MODIFIED requirement restates
the whole base requirement under `openspec/specs/rollback/`; no ADDED
requirement restates a base SHALL; the base `object-commands`
requirement titled 'A verb is one act of the library' against the new
glossary.
(f) Records carry no worktree path, no commit hash, no date of a past
change in an ADR. Judge N12 and N13.

### Pass 5 — The wire guard and the test ledger
Agent: Explore (very thorough). Budget ~90k. After Pass 1, in parallel
with 2, 3 and 4. Scope: every test file in the span's diff; the test
ledgers in the notes of beads `q11a.2` to `q11a.8`; dpaa2-mc
`restool.rs`, `dispatch.rs`, `wire.rs`, `portal_backend.rs`; the fake;
`crates/dpaa2-verify/tests/`. Mandates:
(a) **Ledger audit:** from `git diff main..HEAD`, list every test
edited, moved or deleted, and check it against its ledger line. An
edit with no line, a line that understates the edit, an assertion
removed or loosened, is a finding with both texts quoted.
(b) **Command order is unchanged:** for each of the ten sequences, on
restool, on the portal route and on dispatch, write the command
sequence before and after from the code, and name the test that pins
it. A sequence no test pins is a finding even when the orders match.
Judge N4, N5, N6, N8.
(c) **The fake:** its creates run through its own single changes; each
fault switch has one stated meaning; judge N11 test by test.
(d) **Journal and rollback:** a completed verb's row is identical to
before (compare the record a banked-record replay reads); the partial
row is written only after an act landed and is reversed by rollback;
every `ActError` reader still sees the same cause and code.
(e) **Coverage lost in the move:** a behaviour a deleted or replaced
test pinned that no surviving test pins.

## Amendments after Pass 1 (bind passes 2 to 5 and the synthesis)

- Counts corrected by Pass 1 (`pass1.md` section 2): the old engine has
  66 product functions (232 with its tests module), not 198;
  `McControl` has 13 reads, 17 single changes and 10 row issuers; the
  passes make 14 direct destroy, unbind and bind calls and 5 disconnect
  and set-MAC calls, not 12; product lines went UP by 1,164 over
  `crates/*/src`.
- **The user's question, put after Pass 1 started, which Pass 3 and the
  synthesis must answer plainly:** what did the change accomplish
  against the dualism it was meant to remove, where are the typestates,
  and what is `McControl`'s role now. Two ways into a backend remain:
  the reconciler through the ten `McControl` row issuers, the plumbing
  through `WireControl` one act at a time; each backend and the fake
  repeats the ten thin methods; the backend still picks the row (legacy
  or ruled) by route. Pass 3 mandate (h): design the removal of the ten
  methods so that one generic issuer of a row over `WireControl` serves
  the run, and state for each blocker what it costs: (1) the row choice
  by route, which stage 8 ends; (2) the order tests of dpaa2-mc, which
  could change receiver to the row issuer of dpaa2-api (it is reachable
  from dpaa2-mc; count the call sites and say whether any assertion
  would change); (3) restool's rescan after a connect; (4) the portal's
  one-session plug and connect; (5) dispatch handing a whole create to
  restool, its refusal of a non-default dpio shape, and its gathering
  of each act's frames; (6) `Acting` and `Recording`, which wrap
  `McControl` methods today. Say what `McControl` would hold afterwards
  and whether its name would still be accurate. This is consolidation
  to be recommended or not, with evidence; option c stays the state of
  the branch under review and is not itself a defect.
- Pass 1 findings F1 to F8 and its NOTE rows are inputs: F1, F2, F3 and
  its open question 4 (only restool issues the connect row; the fake's
  connect issues none) go to Pass 3 and Pass 5; F5, F6, F8 to Pass 4.

- **Widened by the user while the passes ran: evaluate the whole gap
  between what was planned and what landed, not only the ten methods.**
  Planned against landed: `McControl` methods 41 down to 27 against 41
  down to 40; the ten sequence methods move to the run against stay on
  every backend; ways into a backend one against still two. Pass 3
  mandate (i), and a section of the synthesis: for each of the three
  rows, why it did not land, what the code looks like today, what the
  target would be, and the cost and risk of reaching it in this change.
  The third row is the centre: every board change has two statements
  of how it is sent, a `McControl` single-change method and a
  `Primitive` carried by `WireControl::actuate`. Map each of the 17
  single changes and each `Primitive` variant to its twin (or name the
  one without a twin), say which callers use which door, and evaluate
  one door: a contract of reads plus one act carrier, with the run as
  the only sender of acts. State what each backend, the fake, `Acting`,
  `Recording`, the journal rows and the banked records would need, and
  which tests would change and how. Give a recommendation with its
  evidence, and say if the earlier judgment that this is too risky
  still holds now that the rows exist.

## Ordering

1 → {2, 3, 4, 5 concurrent} → synthesis. Notes: N2, N9, N10 → Pass 2;
N3, N7, N17 and the layout of N1 → Pass 3; N12, N13 → Pass 4; N4, N5,
N6, N8, N11 → Pass 5; N1, N14, N15, N16, N18 → Pass 1.

## Report schema (every pass; include verbatim in each pass prompt)

One finding per row, no essays:
**ID** (PASSn-Fm) · **file:line** (repo-relative) · **category** (stale /
dead / duplicate / constraint-hole / equivalence-break — behaviour
differs from `main` / guarantee-lost — a promise of the old engine no
code holds / guard-drift — a test or detector weaker than it reads /
leak — logic on the wrong side of a layer / doc-drift / unproven — a
judgment without its self-application check / simplify) ·
**superseded-by** (task number, ruling, bead note, or commit title that
made it stale — MANDATORY for stale claims; a staleness claim without a
superseding event is dropped) · **severity** (breaks-a-claim /
misleads-a-reader / carries-cost) · **disposition** (fix-in-change /
hold-for-stage-8 / drop-to <named home> / amend / delete /
surface-for-user) · **verification** (exact grep, command or test
confirming the fix).
Note rows use ID NOTE-n, default rows DEFAULT-n, and the same fields.
Duplication and consolidation findings cite BOTH sites (file:line
pairs) and state the fold mechanism, what it deletes, and the
readability cost in one line.
Paths are repo-relative; no absolute checkout path and no commit hash
appears in a report.
Fixed footer: what was read, what was deliberately not read, open
questions.

## Synthesis mandate (change-judge, ~60k)

Deduplicate and rank findings across the passes. Drop unanchored
staleness claims and any finding that "fixes" a protected decision.
Deliver:
1. The merged findings ledger, most severe first, with dispositions.
   Notes N1 to N18 and defaults D1 to D13 MUST each appear with a final
   disposition.
2. **Order (B), a verdict:** the phase-out of `engine.rs` is complete
   and every promise and guarantee of the old implementation is held.
   Yes or no, with the function map's exceptions and each software gap
   as an evidence row.
3. **Order (C), a verdict:** the change reduced code and variance. Yes
   or no, with Pass 1's numbers, and the ranked consolidation list
   split into: do now in this change, do with stage 8, do later.
4. A verdict on the wire guard: command order is unchanged on every
   route and is pinned by a test. Yes or no, with evidence rows.
5. Outcomes O1 to O6: met, met in part, or held, one line each.
6. Fix-in-change items as bead-shaped work under epic q11a (title, why,
   acceptance, the tasks.md line under 9.1), sized, in dependency
   order, each folded into the unsealed commit that owns the defect
   where that is possible. The review itself changes nothing.
7. The calls that are the user's: each default recommended for
   overturn, the two model additions, anything marked
   surface-for-user, and what stage 8 inherits.
No guidelines deliverable. At most, nominate a rule amendment if a
finding shows an existing rule failed to stop a defect.

## Budgets

P1 50k · P2 120k · P3 100k · P4 80k · P5 90k · synthesis 60k ≈ 500k
total across five pass agents and the judge. A pass exceeding ~1.5x its
budget stops and reports partial.
