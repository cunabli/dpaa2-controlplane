# Review brief: object-mutations

Slug: `object-mutations` (epic bead `dpaa2-controlplane-zkxr`, roadmap
row 21, review bead `zkxr.39` = tasks.md 4.2). Branch
`ux/object-mutations`. Reviewed span: the 40 commits above `main`, every
one carrying the `Change: object-mutations` trailer, from
'docs(spec): object-mutations takes the rulings made at apply' to
'docs: the object commands' gaps and the roadmap rows are recorded'.
Attribution: `git log --grep='^Change: object-mutations$' main..HEAD`.
Commits are named by title: the stack is unsealed and its ids move.
Tasks 1.1 to 4.1.1 are ticked (32 of 33). 4.2 is this review. Nothing is
pushed.

Net churn over the span (numstat by path): crates/dpaa2-cli
+23,938/−1,042 (family verb files, forms, help and snapshots; most of it
insta snapshots); crates/dpaa2-tools +8,212/−157 (NEW
`orchestration/`: the intent run as one command in `pipeline.rs`, the
mutation in `mutation/`); crates/dpaa2-api +3,196/−332 (the act
vocabulary and `ActError` in `contract/act.rs`, check errors, family
facts, the root contract method); crates/dpaa2-mc +661/−301;
crates/dpaa2-verify +666/−219 (`tests/mutation_replay.rs`, suites);
api/ +2,161/−97 (document kinds, codes E0417 to E0430, help catalogue);
models/orchestration +466 (NEW `mutation.qnt`); models/board
+1,040/−15 (V-OBJECT-1, V-DPSW-5 rev 9, V-ROLLBACK-1 rev 13 and 14,
driver V-CLI-S2-1, banked record); docs/adr +186/−12 (ADR-0030 new;
ADR-0003, ADR-0006, ADR-0010, ADR-0029 amended); scripts +216/−4;
openspec/changes +684/−76; README +17/−4.

Mechanical lint findings are NOT the target. Targets: the change's core
promise as it stands after the rulings taken at apply. Every mutating
act the library carries is one `object` verb. A verb is a library
mutation: read, acts in order, each accepted act checked against the
board, read again, typed verdict; the frontend parses, words and
renders, and holds no act, order or judgment. Families of one shape
share one form. A create plugs by the family's endpoint role
(ADR-0030). The root is the container the run names. No operator act
needs restool. The other targets are the self-application rule for
every judgment the library renders, spec and doc alignment, archive
readiness of the deltas, and the NINE CARRIES below, each of which must
leave the review with a decision.

## Grounding facts (verified 2027-01-01 at the tip named above)

- Rulings: R1 to R34 in the notes of epic `zkxr`; R35 to R44 on
  `zkxr.28`; R45 to R48 on `zkxr.56`; R49 to R53 on `zkxr.59`; R54 to
  R64 on `zkxr.29`; R65 to R71 on `zkxr.30`; R72 to R80 on `zkxr.31`;
  R81 to R88 on `zkxr.32`; R89 to R90 on `zkxr.60`; R91 to R99 on
  `zkxr.33`; R100 to R109 on `zkxr.34`; R110 to R113 on `zkxr.62`;
  R114 to R120 on `zkxr.35`; R121 to R128 on `zkxr.36`; R129 to R139 on
  `zkxr.37`; R140, R141, R146 on `zkxr.64`; R142 to R145, R148 on
  `zkxr.65`; R149, R150 on `zkxr.68`; R151 to R160 on `zkxr.71` and
  `zkxr.72`; R161 to R163 on `zkxr.76`; R164 to R175 on `zkxr.38`;
  R176 to R179 on `zkxr.78`. Standing rules 1 to 53 are in the resume
  notes of epic `zkxr`. All are user-confirmed and NOT reopened.
- Task to bead map: 1.1 = .28; 1.1.1 = .56; 1.1.2 = .58; 1.1.3 = .59;
  1.1.4 = .60; 1.2 = .29; 2.1 to 2.3 = .30 to .32; 3.1 = .33;
  3.1.1 = .61; 3.2 = .34; 3.2.1 = .62; 3.3 = .35; 3.3.1 = .63;
  3.4 = .36; 3.4.1 = .66; 3.5 = .37; 3.5.1 = .64; 3.5.2 = .65;
  3.5.3 = .67; 3.6 = .68; 3.7 = .69; 3.8 = .70; 3.9 = .71;
  3.9.1 to 3.9.4 = .72 to .75; 3.10 = .77; 4.1 = .38; 4.1.1 = .78;
  rulings carrier = .57; re-steer grilling = .76. Every one is closed.
  The only open child is .39.
- Sitting record (4.1.1, bead .78): V-OBJECT-1 rev 1 passed 200/200;
  V-ROLLBACK-1 rev 13 passed its checks and its slot was stopped on a
  FAIL line the suite prints on a passing run, rev 14 fixed that and
  passed; V-DPSW-5 rev 9 did not pass (kernel Oops,
  `docs/upstream/findings.md` finding 52 recurrence). Four VERDICTS
  entries, the README ledger rows and the outcome table of
  'Sitting: object commands', the evidence record
  `models/board/evidence/object-mutations-s2-2027-01-01.record.txt`.
  The archive lives outside the checkout.
- **Deliberate decisions that findings must not "fix":**
  1. The architecture debt is fixed in ONE NEW CHANGE,
     `typed-orchestration` (roadmap row 22, seed bead
     `dpaa2-controlplane-4g87`), proposed after this change is archived
     (R161 to R163). Its content: plumbing verbs as the only atoms, the
     intent run composed from them, adapters holding single commands
     only, one run value owning the root. The two debts design.md names
     under 'Two debts the next change deletes' are therefore protected:
     a verb asking the backend for the root mid-work, and the adapters'
     own create sequences that plug before they label. A finding that
     restates either is dropped. A THIRD debt of the same kind that
     design.md does not name is a finding, disposition drop-to bead
     4g87.
  2. The convergence engine is not moved onto the object verbs and
     keeps plug then label; the object verbs issue label then plug
     (ADR-0010, task 3.7).
  3. Library work is admitted where it is domain, orchestration or a
     judgment (user principle of 2026-12-30, R49 to R52): the mutation,
     its verbs and table, the act vocabulary, the check errors, the
     family facts. The proposal's 'alters no business logic' and the
     bead descriptions' 'no library change' predate it (carry 2).
  4. No consent, no prompt, no rollback, no intent file for plumbing
     (D4). Exits 0, 2, 3, 4 as D5 states; values of one command line
     that disagree exit 2 (standing rules 18 and 29).
  5. One option name carries one meaning and one kind of value across
     the tree; a fixed word is kebab-case; a comma list takes the
     report's words; one word per family (standing rules 19, 34, 35,
     44). Accepted strings are not reworded (R141, R146).
  6. `dpaiop` is list only; `dpmac` has `config --label` only; the
     'Not offered' table of design.md is ruled.
  7. design.md 'Recorded gaps' was read and accepted by the user. A
     listed gap is not a finding. An entry that is wrong, a gap that is
     missing, or a gap an offline test could close (carry 4) is.
  8. V-DPSW-5 rev 9 is banked as not passed; no re-sit before the
     failed interface-driver probe is explained offline (carry 8).
  9. No sealing is proposed; an amendable stack is the working method.
     No finding recommends sealing, a per-commit rebuild, or a re-sit.
  10. All protected decisions of prior epic reviews bind as before
      (see the nested-cli brief under `openspec/changes/archive/`).
      Board evidence archives stay OUTSIDE the checkout.
- **Pre-logged carries.** The passes CONFIRM each one, locate it
  precisely (file:line or bead id) and propose a disposition: FIX in
  this change (bead-shaped, child of zkxr, tasks.md line under 4.2), or
  DROP recorded with its destination named (bead 4g87, ledger bead
  `dpaa2-controlplane-flx`, a ledger row, an ADR). "Noted" is not a
  disposition.
  (1) The main-loop structure calls of task 3.5.1, made while the user
      was away and never put to them (bead `zkxr.64`): the admit piece
      of the edge row run before the plugs; the dpci peer type
      `OtherEnd` that can only be built for a different dpci; the dpci
      object type `PairEnd`; the widened fake hooks; one `ActError`
      constructor for a refused wire act and `act_on_the_wire` as the
      one sender. Judge each against the crate's existing structure
      (`mutation/edge.rs`, `mutation/command.rs`, the dpni row).
  (2) proposal.md says 'This change alters no business logic' and
      lists `crates/dpaa2-cli` as the crate touched; the bead
      descriptions say 'no library, backend or engine change'. What
      landed differs by ruling (protected item 3). Name each sentence
      of proposal.md and design.md that states an overturned decision
      and carries no bracketed supersession note.
  (3) Operator-facing text committed without a line-by-line read by the
      user: the four README usage rows and the paragraph on how the
      mutating verbs behave; ADR-0029 decision 9; the invalid-sentence
      rule in `api/README.md`. Check each against the code and the
      catalogue voice rules in `api/README.md`; quote any sentence that
      is wrong or reads as dev jargon.
  (4) design.md lists under 'Not proven on the board' that a connect on
      an already plugged interface issues no assign, 'and no test
      counts the acts'. Standing rule 7 sends to the gap list only what
      no backend can read or hardware must prove. Judge whether an
      offline test on the fake (its audit of issued acts) closes this,
      and sweep 'Where the fake board differs from a board' for entries
      an edit to the fake closes at small cost.
  (5) The self-application rule (project CLAUDE.md rule 6): every
      judgment the engine renders ships a fixpoint test and a twin-side
      verdict re-derivation in replay. Judgments this change added: the
      mutation verdict; each check of an accepted act; the plug refusal
      of task 3.10 (two family facts that twin the model's); the dpci
      priority-count law; the endpoint role and the plug it decides;
      the demux pair law as the verbs call it. For each, name the model
      statement, the Rust twin, the fixpoint test and the replay
      re-derivation, or the one that is missing.
  (6) Archive readiness. The deltas are ADDED x8 in object-commands and
      MODIFIED in cli-command-tree (two requirements), mc-backend (one)
      and reconciler (one). For each MODIFIED requirement confirm the
      base requirement exists under `openspec/specs/` with the same
      header and that the delta restates the whole requirement, not a
      fragment. For each ADDED requirement confirm no base requirement
      already states the same SHALL.
  (7) Library findings this change sent to ledger beads: the dpaa2-mc
      pool and populate layering and the dpaa2-tools target layout on
      `dpaa2-controlplane-flx`; the `Acting` wrapper's retirement on
      `dpaa2-controlplane-t4s`. Confirm each entry exists in source
      terms (the code it names is still as described) so the next
      change inherits true statements.
  (8) Why the interface-driver probe of the flat intent's `dpni` fails
      in a kernel-bound child container (the lead behind both V-DPSW-5
      Oopses) is owned by no task. Confirm the V-DPSW-5 ledger row and
      finding 52 record the lead and the no-re-sit condition. Surface
      it for the user's close-out call: an owner is theirs to name.
  (9) The epic's promise at close: 'restool is no longer needed for any
      operator act'. From the library's family-by-verb table, the
      'Not offered' and 'Carried by the library, exposed by no verb'
      lists, and the restool commands the `ls-main` script issues
      under its entry points (ls-addni, ls-addsw, ls-addmux,
      ls-listmac, ls-listni, ls-delete and their kin; the script is
      `scripts/ls-main` of the restool source tree `RESTOOL_PATH`
      names), name any operator act that still needs restool. Do not judge the restool backend itself: it stays as a
      route.
- Gates recorded green at the last commit: quality-floor.sh, pre-commit
  lints, strict openspec validate. Pass 1 re-runs the offline set.
- Out of scope: re-running board suites (offline only); push policy;
  the untracked `models/helpers/__pycache__/`; beads Dolt sync;
  `quint verify` (never run: it downloads Apalache); the content of
  `typed-orchestration`; everything prior reviews judged that this
  change did not touch.

## Passes

### Pass 1 — Residue, deferrals, and verify re-run
Agent: Explore (medium). Budget ~40k. Runs first and feeds the others.
From the repo root, with `CARGO_INCREMENTAL=0` and `RESTOOL_PATH` set
to the restool source tree (the sibling build tree
`../../.build/src/restool` relative to the main checkout), re-run
`scripts/checks/quality-floor.sh` end to end, tee its output under
`target/gate-logs/`, and record headline counts (name any non-green
lane). Run `pnpm --config.verify-deps-before-run=false openspec
validate object-mutations --strict`. Never run `quint verify`. Sweep
change-touched files for `todo!`, `unimplemented!`, `dbg!`,
`#[allow(dead_code)]`, `#[expect(dead_code)]`, `#[ignore]` (the
family-table equality test must no longer carry one), commented-out
code, pending `.snap.new` files, and `ponytail:` marks. List every
production use of a root constant the detector of task 3.9.4 would
miss (a literal `dprc.1` or `Dprc(1)` outside tests, help text and
defaults of `--root`). Confirm by `git status` that the tree is clean
apart from `models/helpers/__pycache__/`. Locate all nine carries and
classify each; own carry 7.

### Pass 2 — Library mutation and the frontend boundary
Agent: software-architect. Budget ~80k. After Pass 1, in parallel with
3 and 4. Scope: `crates/dpaa2-tools/src/orchestration/`,
`crates/dpaa2-cli/src/object/`, and the dpaa2-api and dpaa2-mc deltas
over the span. Mandates:
(a) **The frontend holds no act, order or judgment (D1):** name any
frontend code that issues, splits, joins or reorders library calls,
compares reads, or decides a refusal the library could decide. The
ruled exceptions are exit mapping, usage errors through `CrossChecked`
that ask the library, and rendering.
(b) **One form per shape (standing rules 15, 24, 27, 37):** every
family is a row of `lifecycle!`, `interfaces!` or `edges!` where its
shape fits; helpers two families use live in `mutation/command.rs` and
`object/verbs.rs`. Name any second copy of an existing shape, any
per-family parsing or dispatch, and any family file holding a helper
another family calls.
(c) **No verb answers on the backend's word (standing rules 1, 2):**
every act a verb issues is wrapped in `Accepted` and consumed by
exactly one of check, left_to_the_verdict, not_readable; an order the
board requires is forced by type. Name any act that escapes, and any
`not_readable` beyond the container lock.
(d) **A law is called, never restated (standing rule 28):** each
refusal calls the dpaa2-api twin of the model's law. Name any restated
law.
(e) **Layering:** dpaa2-api gains only contracts of the public library
(R110); `intent/` never imports from `plan/`; `Error` stays small; no
new dependency. Classify every dpaa2-api and dpaa2-mc hunk as
contract, check error, family fact, read added for a check (D2 names
two), the `dpio` wire create shape, root contract, or OTHER. An OTHER
hunk must cite a ruling or task; an uncited one is a finding.
(f) **Carry 1:** judge the five structure calls.
(g) **Protected item 1:** name any debt of the run-scoped-fact kind
that design.md does not list.

### Pass 3 — Spec, docs and archive readiness
Agent: spec-align. Budget ~70k. After Pass 1, in parallel with 2 and 4.
Scope: `openspec/changes/object-mutations/{proposal,design,tasks}.md`,
the four delta spec files, against shipped code; ADR-0030 and the
amended ADR-0003 section 6, ADR-0006, ADR-0010, ADR-0029; README usage
rows; `docs/ROADMAP.md` rows 21 and 22; the crate lines of CLAUDE.md;
`api/README.md`. For every scenario of the eight ADDED and four
MODIFIED requirements, name its executing check (insta snapshot,
unit or integration test, floor step, cue vet, or a banked V-OBJECT-1
item) and confirm it exists. Verify the ADRs are atemporal and cite
stable ids only (no commit hash, no date of a past change, no worktree
path). Verify the family-by-verb matrix printed in ADR-0030 is held to
the library's table and the model's `endpointPorts` by a test (task
3.6). Verify every tasks.md line's claim against the code it names.
Own carries 2, 3, 6 and 9. Disposition Pass 1's doc-side hits.

### Pass 4 — Judgments, model, operator surface and board record
Agent: software-architect. Budget ~70k. After Pass 1, in parallel with
2 and 3. Scope: `models/orchestration/mutation.qnt`, the model lines
this change added under `models/core/` and `models/families/`,
`models/COVERAGE.md`, `crates/dpaa2-verify/tests/mutation_replay.rs`,
`api/` (document kinds, codes E0417 to E0430, the help catalogue and
its `invalid` sentences, fixtures, gen/), the help snapshots of the
object verbs, and the `models/board/` delta. Mandates:
(a) **Carry 5:** the per-judgment table of model statement, Rust twin,
fixpoint test, replay re-derivation.
(b) **Model is the spec:** the Rust verdict, check and verb types are
structurally isomorphic to the model's (sum for sum, payload for
payload); names are full words on both sides.
(c) **Catalogue law:** codes E0417 to E0430 are in `published.txt`,
never reuse a number, each has a sentence that differs from the
library's own error text, each is reached by one library test and one
frontend scenario; a board-deciding refusal is E04xx and a
command-shape refusal E01xx (standing rule 30).
(d) **Help law:** every option states its default one way (task 3.8);
every refused value is a catalogue `invalid` sentence; short lines fit
the catalogue's limit; no process reference in any emitted string.
(e) **Option contract:** the tests that hold one meaning per option
name, one sample per argument name and option to report key; judge
each entry of `OWN_VALUES_PER_FAMILY` and `SETS_SEVERAL` as a reviewed
exception or an escape hatch.
(f) **Board record:** V-OBJECT-1's preflight on the fake renders and
converges what the suite runs; the four VERDICTS entries resolve to
the evidence record; every RECORD step's outcome is in the ledger row;
the 'Recorded gaps' section of design.md agrees with the ledger row
line by line (a proven item still listed, or an unproven one missing,
is a finding). Own carries 4 and 8.

## Ordering

1 → {2, 3, 4 concurrent} → synthesis. Pass 1's classification feeds all
three passes. Carries: 1 → Pass 2; 2, 3, 6, 9 → Pass 3; 4, 5, 8 →
Pass 4; 7 → Pass 1.

## Report schema (every pass; include verbatim in each pass prompt)

One finding per row, no essays:
**ID** (PASSn-Fm) · **file:line** (repo-relative) · **category** (stale /
dead / duplicate / constraint-hole / equivalence-break / guard-drift /
leak — logic on the wrong side of the library/frontend or sans-io seam /
doc-drift / voice — human text outside the catalogue or in dev jargon /
unproven — a judgment without its self-application check / simplify) ·
**superseded-by** (task number, ruling, bead comment, or commit title
that made it stale — MANDATORY for stale claims; a staleness claim
without a superseding event is dropped) · **severity**
(breaks-a-claim / misleads-a-reader / carries-cost) · **disposition**
(fix-in-change / drop-to <named home> / amend / delete) ·
**verification** (exact grep, command or test confirming the fix).
Carry rows use ID CARRY-n and the same fields.
Duplication findings cite BOTH sites (file:line pairs) and state the
fold mechanism plus readability cost in one line.
Paths are repo-relative; no absolute checkout path appears in a report.
Fixed footer: what was read, what was deliberately not read, open
questions.

## Synthesis mandate (change-judge, ~50k)

Deduplicate and rank findings across the passes. Drop unanchored
staleness claims and any finding that "fixes" a protected decision.
Deliver:
1. The merged findings ledger, most severe first, with dispositions.
   The nine carries MUST each appear with a final disposition:
   fix-in-change (bead shape: title, why, acceptance, and the tasks.md
   line under 4.2) or drop-to (named home). Carry 8 is surfaced for the
   user, not decided.
2. A verdict on the core promise: every library-carried mutating act
   is a verb; a verb is a checked library mutation with a typed
   verdict; the frontend holds no act, order or judgment; no operator
   act needs restool. Yes or no, with evidence rows.
3. A verdict on structure law: one form per shape, laws called and not
   restated, every judgment with its model statement, twin, fixpoint
   test and replay re-derivation. Yes or no, with evidence rows.
4. A verdict on archive readiness: deltas sync cleanly onto the base
   specs; overturned text is annotated; the gap list is true. Yes or
   no, with evidence rows.
5. Fix-in-change items as bead-shaped work under epic zkxr, sized, in
   dependency order, each folded into the unsealed commit that owns the
   defect where that is possible. The review itself changes nothing.
6. The list of findings dropped to bead 4g87, as facts the
   `typed-orchestration` grilling inherits.
No guidelines deliverable. At most, nominate a rule amendment if a
finding shows an existing rule failed to stop a defect.

## Budgets

P1 40k · P2 80k · P3 70k · P4 70k · synthesis 50k ≈ 310k total across
four pass agents and the judge. A pass exceeding ~1.5x its budget stops
and reports partial.
