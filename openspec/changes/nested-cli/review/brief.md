# Review brief: nested-cli epic

Slug: `nested-cli` (epic bead `dpaa2-controlplane-zkxr`, roadmap row 20,
review bead `zkxr.27` = tasks.md 6.3). Branch `ux/nested-cli`. Reviewed span:
the 44 commits from merge-base f5175d8 to 40474ea carrying the
`Change: nested-cli` trailer, from d1ad3a6 (the proposal) to 40474ea
(the 5.10 sitting banked). One commit in the span, ebf4870
(`Change: object-mutations`, the proposal of change 2), is OUT of scope
except where pre-logged carries point into its tasks.md. Attribution:
`git log --grep='^Change: nested-cli$' f5175d8..HEAD`. Tasks 1.1–6.2 are
ticked. 6.3 is this review. 3.1.1 (bead `.45`) is parked behind
`t799.14` (see protected item 10). Nothing is pushed.

Net churn over the span (numstat by top-level path): crates/dpaa2-cli
+48,283 (NEW crate; most of it insta/trycmd snapshots);
crates/dpaa2-tools +691/−6,341 (frontend moved out, gates answer with
types); crates/dpaa2-mc +726/−84 (one-read container listing, VFIO
handoff wait); crates/dpaa2-api +543/−66 (typed refusals, JSON
contract); crates/dpaa2-trace +248/−7; crates/dpaa2-verify +154/−24;
crates/dpaa2-hal +33/−6; crates/dpaa2-config +4/−14; api/ +4,437 (NEW:
CUE output schema, error catalogue, fixtures, gen/error.json);
models/board +1,517/−495 (suites on nested commands, the sitting
script, banked record); models/families +144/−5; docs/adr +159/−8
(ADR-0029 new, ADR-0018 amendment); CONTEXT.md +41; README +36/−42;
packaging +18/−11; scripts +385/−6 (process-reference scans, floor).

Mechanical lint findings are NOT the target. Targets: the change's
core promise. One `dpaa2ctl` binary in its own crate exposes four
parents (intent, object, mc, systemd) with globals, a fixed table/JSON
shape per verb, a JSON contract held by CUE, rustc-style public error
codes from one catalogue, and a total ban on process references in
anything the binary emits. The library is not touched beyond
presentation (R27 scope: no business-logic change). The other targets
are architecture law (R31 modular by outcome, R27 traits + one macro
table per contract), spec/doc alignment, and the SIX USER-NAMED ITEMS
below, each of which must leave the review with a decision.

## Grounding facts (verified 2026-12-19 at 40474ea)

- Rulings R1–R34 are in the notes of epic `zkxr`, and the 1.2.1 rulings
  G1–G5 are on bead `zkxr.41`. Design D1–D17 are in design.md. All are
  user-confirmed and NOT reopened by this review.
- Task→bead map: 1.1–1.4 = zkxr.1–.4; 1.2.1 = .41; 2.1–2.5 = .5–.9;
  2.1.1 = .43; 2.3.1 = .44; 3.1–3.4 = .10–.13; 3.1.1 = .45 (parked);
  3.1.2 = .46; 4.1 = .14; 4.1.1 = .47; 4.1.2 = .48; 4.2 = .15;
  5.1–5.9 = .16–.24; 5.3.1 = .49; 5.5.1 = .50; 5.10 = .51; 6.1 = .25;
  6.2 = .26; floor fix = .42. Open children besides .27: the
  object-mutations beads .28–.39 (change 2, out of scope) and .40
  (bug, see carry 8).
- Sitting record (5.10, bead .51): banked at 40474ea with 13 VERDICTS
  entries, the README ledger and slot table, the finding-52
  recurrence, and the archive at
  `~/dpaa2-board-evidence/nested-cli-s1-2026-12-19.tar.gz` outside the
  checkout. V-DPSW-5 rev 8 was stopped by a kernel fault after tool
  steps 0–5 passed (docs/upstream/findings.md finding 52).
- **Deliberate decisions that findings must not "fix":**
  1. Four parents, no top-level shortcuts, no aliases, closed verb
     vocabulary (R2, R8, R13, R16). systemd composes over intent, one
     way only.
  2. Table layout is free and JSON is the contract (R5, R6, R7). There
     is no column selection, no YAML, no TTY-dependent shape, and the
     CUE schema is hand-written with no codegen.
  3. Color follows the conservative auto policy, output is ASCII only,
     and color never carries meaning alone (R22).
  4. Exit codes are 0/1/2/3/4 as R20 states. intent plan exits 0
     whenever it produces a plan (design call c).
  5. Provenance carried as library data is NOT printed, and plain-words
     reasons replace it (R19). Library provenance fields stay for the
     harness.
  6. dpaa2-tools keeps its name, and engine.rs is not broken up (R24).
  7. TUI, mc metrics and plumbing input documents are out (R25, R15,
     R12).
  8. The dprc listing and the family reads on dpci, dpaiop, dpdcei,
     dpdmai and dprtc go over the wire seam. A show that cannot be
     reached is a recorded gap, never a stub (R17).
  9. Committed board-suite scripts from earlier changes stay as
     records (R13). Generated suite scripts are never regenerated in
     place.
  10. V-DPSW-5 rev 9 is written into object-mutations tasks.md 4.1
      (user ruling). 3.1.1 (`.45`) stays parked. Its leaving the change
      is a USER call at close-out, not a finding.
  11. All protected decisions of prior epic reviews bind as before.
      Board evidence archives stay OUTSIDE the checkout.
- **Pre-logged carries.** The passes CONFIRM each one, locate it
  precisely (file:line or bead id) and propose a disposition: FIX in
  this change (bead-shaped, child of zkxr, tasks.md line), or DROP
  recorded with its destination named (another change's tasks.md line,
  an existing bead, an ADR or findings entry). "Noted" is not a
  disposition.
  (1) The `intent plan` table shows no pool census. Check whether the
      plan report type carries the census (then it is a renderer gap)
      or not (then it is a report-shape gap). Check whether JSON
      carries it.
  (2) E0500's detail reads "errno 119 / no status copied back". The
      text comes from the library error (`crates/dpaa2-api/src/core/
      error.rs`) and reaches the human through the catalogue. Judge it
      against the rule that everything a human reads comes from the
      CUE catalogue under `api/error/`, written for someone with no
      knowledge of the dev process. The raw value belongs in JSON
      `firmware_status`, not in the sentence.
  (3) TEST HOLD lines print on normal stderr
      (`crates/dpaa2-tools/src/engine.rs:2961`, `:2965`). This is a
      test-only switch shipping in the product, against R23 ("no
      test-only switch ships in the product"). Locate its env/config
      gate, its board consumer, and whether it can leave the product
      path or must move behind -v or a dev-only build.
  (4) A failure partway through a run does not name the step that
      failed. This needs the Recording seam
      (`crates/dpaa2-api/src/contract/recording.rs`, consumed in
      `crates/dpaa2-cli/src/intent/apply/passes.rs`). Judge whether the
      seam already carries the act so the CLI only fails to render it
      (fix here), or whether the library must carry more (a library
      change, which is out of R27 scope here, so it is a drop to a
      named home).
  (5) V-DPSW-5's capture sees only restool. Determine why: the tap
      scope or the suite's backend selection. Judge whether rev 9
      (object-mutations 4.1) inherits the defect unless the fix is
      named there.
  (6) The dpci, dpdcei and dpdmai reads are unproven on hardware
      because no such object exists at boot. Proposed home:
      object-mutations, where create makes them exist. Confirm a
      tasks.md line there names this proof. If none exists, that is a
      finding.
  (7) The parked 3.1.1 (`.45`). Confirm its state and dependency on
      `t799.14`, and that the spec scenario it owes is marked
      accordingly (1511ec3). Surface it for the user's close-out call.
      Do not judge it.
  (8) Bead `.40` (pre-commit shellcheck misresolves its root from a
      worktree and skips) is OPEN under the epic. Judge whether it was
      fixed in passing (9c07d68 fixed the descriptor lane, a sibling)
      or still holds, and whether it gates archive.
- Gates recorded green at the seals: quality-floor.sh, strict openspec
  validate, `cue vet -c` over JSON snapshots, process-reference scans
  enforcing since 6.1 (52889ff). Pass 1 re-runs the offline set.
- Out of scope: object-mutations content beyond the carries;
  re-running board suites (offline only); push policy; the untracked
  `models/helpers/__pycache__/`; beads Dolt sync; everything prior
  reviews judged that this change did not touch.

## Passes

### Pass 1 — Residue, deferrals, and verify re-run
Agent: Explore (medium). Budget ~40k. Runs first and feeds the others.
Re-run `scripts/checks/quality-floor.sh` end to end and record headline
counts (name any non-green suite). Run
`pnpm openspec validate nested-cli --strict` or the repo-idiomatic
form. Sweep change-touched files for `todo!`, `unimplemented!`,
`dbg!`, `#[allow(dead_code)]`, commented-out code, and stale text that
names the old flat commands (`dry-run`, `ensure`, `scan`,
`--southbound`, `--container` as a global, `--intent`) in present
tense outside committed board-suite records (protected item 9). Grep
every `std::env::var` read in non-test code of dpaa2-cli and
dpaa2-tools and list each with its consumer (this feeds carry 3).
Confirm by `git status` that the tree is clean apart from
`models/helpers/__pycache__/`. Locate all eight carries and classify
each. Confirm no unmarked `ponytail:`-class simplification.

### Pass 2 — CLI architecture and library boundary
Agent: software-architect. Budget ~70k. After Pass 1, in parallel with
3 and 4. Scope: `crates/dpaa2-cli/src/`, plus the library-crate deltas
(dpaa2-tools, dpaa2-mc, dpaa2-api, dpaa2-trace, dpaa2-hal,
dpaa2-config) over the span. Mandates:
(a) **Modular by outcome (R31, D17):** the module tree mirrors the
command tree; shared modules (report/, error/, board, trace) know no
command; command modules import each other only along
systemd::service → intent. The two layout tests exist and would fail
on a violation.
(b) **Written once (R27, R31):** one trait per verb, generic dispatch,
ONE declarative macro table per contract (commands, families, report
fields, error codes). Name any hand-written dispatch over commands or
families, and any per-family duplication the macro should carry.
(c) **Library boundary (R27 scope, R19 exception):** classify every
library-crate hunk as presentation-only, text-only rewording, typed
refusal surfacing (f448aba, 64a67fe), or behavior. Behavior hunks (the
one-read listing c25b58c, the VFIO handoff wait 8bd4a99) must each
cite a ruling or task that admits them. An unadmitted behavior change
is a finding.
(d) **Sans-io and the run function:** main calls the one run function
(args, backend, stdout, stderr) → exit code; stdout carries the result
only and stderr carries diagnostics only; no test-only switch in the
product (carry 3, R23).
(e) **Carry 4:** trace the mid-run failure path from the engine
through the Recording seam to the error report and decide where the
act's name is lost.

### Pass 3 — Spec and docs alignment
Agent: spec-align. Budget ~60k. After Pass 1, in parallel with 2 and 4.
Scope: `openspec/changes/nested-cli/{proposal,design,tasks}.md`, the
eight spec files (cli-command-tree, cli-error-codes,
cli-output-contract, mc-commands, object-commands, provisioning-cli,
quality-floor, system-integration) against shipped code; ADR-0029, the
ADR-0018 amendment, CONTEXT.md operator-surface terms, README usage,
the ROADMAP row 20 status, and the packaging README. For every scenario,
name its executing check (insta/trycmd snapshot, unit/integration test,
floor step, cue vet, or banked sitting verdict) and confirm it exists
and runs. Verify design.md's Open Questions each carry a verified
answer (task 6.2). Verify the ADRs are atemporal and cite stable IDs
only. Verify every README command example is a trycmd case. Carry 6:
confirm object-mutations tasks.md names the hardware proof of the
dpci/dpdcei/dpdmai reads. Carry 7: confirm the spec text of 3.1.1's
scenario matches its parked state. Disposition Pass 1's doc-side hits.

### Pass 4 — Operator surface and board record
Agent: software-architect. Budget ~60k. After Pass 1, in parallel with
2 and 3. Scope: `api/` (output schema, error catalogue, fixtures,
gen/), the CLI's error mapping and renderers, the help tree snapshots,
the process-reference scans in `scripts/checks/`, and the
`models/board/` delta (suites on nested commands, the 5.10 sitting
script 1863f5d, banked record 40474ea). Mandates:
(a) **One voice:** every string a human reads from the binary (help,
table, error message, hint, detail, diagnostics at every verbosity)
comes from the CUE catalogue or a renderer whose text is reviewed
there. Name each human-facing string that bypasses the catalogue or
reads as dev jargon (errno numbers, internal type names, "status
copied back", seam names). Carry 2 is the known instance. Sweep for
siblings.
(b) **Catalogue law (R20):** codes are never reused; `published.txt`
pins them; there is a test for an unmapped library error and for a
renumbered or removed code; `--explain` covers every code.
(c) **JSON contract (R7):** every JSON snapshot is vetted by `cue vet
-c` in the floor; each document carries kind and schema_version; the
error document carries firmware_status raw.
(d) **Reference ban (R19):** both scans enforce; the help-tree walk
test exists; name any escape hatch (allowlist entries) and judge each.
(e) **Carry 1:** the plan report's census, in the table and in JSON.
(f) **Board record:** every suite rewritten to nested commands keeps
its assertions (R27 carry-over); the sitting script archives its
record (scripted-operator rule); the 13 VERDICTS entries resolve to the
banked archive. Carry 5: why V-DPSW-5's capture sees only restool, and
whether rev 9 inherits it.

## Ordering

1 → {2, 3, 4 concurrent} → synthesis. Pass 1's classification feeds all
three passes. The carries are owned as follows: 1 → Pass 4; 2 → Pass 4;
3 → Pass 2; 4 → Pass 2; 5 → Pass 4; 6 → Pass 3; 7 → Pass 3; 8 → Pass 1.

## Report schema (every pass; include verbatim in each pass prompt)

One finding per row, no essays:
**ID** (PASSn-Fm) · **file:line** (absolute) · **category** (stale / dead /
duplicate / constraint-hole / equivalence-break / guard-drift / leak —
logic on the wrong side of the sans-io or library/frontend seam /
doc-drift / voice — human text outside the catalogue or in dev jargon /
simplify) · **superseded-by** (task number, bead comment, or commit
that made it stale — MANDATORY for stale claims; a staleness claim
without a superseding event is dropped) · **severity** (breaks-a-claim /
misleads-a-reader / carries-cost) · **disposition** (fix-in-change /
drop-to <named home> / amend / delete) · **verification** (exact
grep/command/test confirming the fix).
Carry rows use ID CARRY-n and the same fields.
Duplication findings cite BOTH sites (file:line pairs) and state the
fold mechanism plus readability cost in one line.
Fixed footer: what was read, what was deliberately not read, open
questions.

## Synthesis mandate (change-judge, ~50k)

Deduplicate and rank findings across the passes. Drop unanchored
staleness claims and any finding that "fixes" a protected decision.
Deliver:
1. The merged findings ledger, most severe first, with dispositions.
   The eight carries MUST each appear with a final disposition:
   fix-in-change (bead shape: title, why, acceptance, and the tasks.md
   line under 6.3) or drop-to (named home, existing or to be written
   into another change's tasks.md). Carry 7 is surfaced for the user,
   not decided.
2. A verdict on the core promise: four parents, contract JSON vetted,
   public codes from one catalogue, zero process references emitted,
   library untouched beyond admitted hunks. Yes or no, with evidence
   rows.
3. A verdict on architecture law: R31 layout held by tests, one macro
   table per contract, no test-only switch in the product. Yes or no,
   with evidence rows.
4. Fix-in-change items as bead-shaped work under epic zkxr, sized, in
   dependency order. The review itself changes nothing.
No guidelines deliverable. At most, nominate a rule amendment if a
finding shows an existing rule failed to stop a defect. Candidate:
carry 3 shipped past R23 with green gates. Judge whether a floor check
for test-only env gates in non-test code would have caught it.

## Budgets

P1 40k · P2 70k · P3 60k · P4 60k · synthesis 50k ≈ 280k total across
four pass agents and the judge. A pass exceeding ~1.5x its budget stops
and reports partial.
