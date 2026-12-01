# Review brief: tier-c-families epic

Slug: `tier-c-families` (epic bead `dpaa2-controlplane-lvt1`, roadmap row
#13, the LAST family-porting change). Reviewed span: 39 commits attributed
by the `Change: tier-c-families` trailer, 0c9f7cc (proposal, 2026-11-29)
through 5efcf68 (8.4 spec sync, 2026-12-01), PLUS two trailer-less fixup
commits in the span that belong to it: 19ee9ec (fixup of 615eb3a, the S1
sitting stamp) and f10cb12 (fixup of c87647a, one COVERAGE.md line) — both
await USER autosquash, a standing user call, not a finding. The span
interleaves with the trace-consolidation tail (20 commits, archived
2026-11-30 at its own review), one `adr-0016` process commit (f5db1bd),
two dependabot bumps and one toolchain pin — all OUT of scope.
Attribution is mechanical: `git log --grep='^Change: tier-c-families$'`.
Tasks 23/23 ticked (22 numbered + 6.0 tap rider). All 27 lvt1.* child
beads CLOSED (22 task beads, the 6.0 tap bead lvt1.23, rev-kill beads
lvt1.24/.25/.26, and 8.3a lvt1.27); epic `lvt1` itself OPEN ("eligible
for close" — closes with the change at archive, a main-loop close-out
item, not a finding). NOT pushed (89 ahead of origin/main — push policy
is a standing user call, out of scope).

Net churn (summed per-commit numstat over the 39 commits, 123 distinct
files): crates/dpaa2-hal +1,367/−19 (six new families/ sums, ledger
schema `unreachable`, FslMcSysfs rescan write); crates/dpaa2-mc
+1,463/−194 (tier-C routing arms, CreateShape/Probe/WireRead variants,
ledger projection fix, probe acts); crates/dpaa2-api +502/−6 (tier-C
read faces); crates/dpaa2-verify +2,646/−137 (S1/S2 rendering, vacuity
rulings, refusal-differential verdict, tap-below-ioctl, byte-diff rows,
register sweep); crates/dpaa2-tools +962/−4; data/ +2,478/−255 (ledger
flips, evidence, operands, refusal probes, 4 refusal fixtures);
models/board +2,232/−8 (V-TIERC-S1-1, V-TIERC-S2-1, V-HAL-1, VERDICTS
rows, S2 evidence record); models/helpers +28/−9; docs/adr +17 (ADR-0026
amendment); docs/baseline +91/−29 (six family registers + ioctl-policy);
docs/findings/mc-status-errno-witnesses.md +63 (NEW);
docs/ROADMAP.md +41/−4 (Restool endgame); openspec/changes +700/−52;
scripts/checks +6/−5.

Mechanical lint findings are NOT the target. Targets: the change's core
promise (ZERO ledger rows reading restool as production backend — 32
flipped on evidence, 4 dpaiop reads `unreachable` on structural
evidence, dpmng housekeeping; the production engine converges, observes,
and tears down with restool absent from the filesystem; typed sums keep
all 36 tier-C verbs encoded), evidence honesty (every flip row's
evidence ids resolve to real banked records; the tap refereed every
refusal verdict; the unwitnessed 0x6↔errno mapping banked as a finding,
never silently promoted), the USER-NAMED MANDATE from tasks.md's
workflow follow-up — hunt claims backed only by source reading and
verify each has a named witness (register row, sitting, or calibration
re-proof) — the self-application discipline (project rule 6: fixpoint +
twin-side re-derivation on every new judgment, here the
refusal-differential verdict and the `unreachable` schema gate), and
doc/spec alignment across the D1–D9 design plus the two deltas.

## Grounding facts (verified 2026-12-01, re-verify only if main moved)

- Group→bead map: 1.1–1.4 = lvt1.1–.4; 2.1/2.2 = lvt1.5/.6; 3.1–3.3 =
  lvt1.7–.9; 4.1/4.2 = lvt1.10/.11; 5.1 = lvt1.12; 6.0 = lvt1.23;
  6.1–6.3 = lvt1.13–.15; 7.1–7.3 = lvt1.16–.18; 8.1–8.4 = lvt1.19–.22;
  8.3a script = lvt1.27. Sitting records live on lvt1.14 (S1,
  2026-11-30) and lvt1.17 (S2, 2026-12-01) comments; the scoping record
  is bead `dpaa2-controlplane-xf6b` (user-confirmed 2026-11-29,
  decisions NOT reopened by this review).
- Campaign result: S1 PASSED at rev 4 after three recorded kills —
  rev1 = LEDGER_PROJECTION missing tier-C restool rows (lvt1.24, fix
  c152650), rev2 = tap delete-of-absent warning polluting the capture
  stream (lvt1.25, fix 6225a86), rev3 = family observe differential
  under-enumeration (lvt1.26, fix d6417a6). S2 PASSED at rev 1
  (09d69fa). Flips: dpci/dpdcei/dpdmai/dpdbg at 6.3 (b66a75a +
  c152650-gated), dpaiop refusal-four + dprtc + the four `unreachable`
  reads at 7.3 (93b3806 — "no ledger row rides restool").
  V-HAL-1 = the restool-absent acceptance (8f90ac2 script, fee3f11
  pass), execve-tap record proving no restool spawn.
- **Deliberate decisions findings must not "fix"** (each recorded in
  design.md, the xf6b scoping record, an ADR, a bead, or a sealed
  commit body):
  1. restool stays the verify-side oracle FOREVER (standing rule,
     proposal ¶1); the restool-absent acceptance removes it from the
     PRODUCTION path only. A finding proposing verify-side removal
     re-litigates.
  2. Typestate-correct, NOT bug-for-bug (D4): Dpci options-less
     (DPCI-I2), Dpdmai explicit num_queues (DPDMAI-I5), dprtc/dpdbg
     type-level singletons (dpdbg root-pinned, id 0 marshalled),
     asymmetric dpci pair refused at the type; restool's client bugs
     deliberately die with the client.
  3. `unreachable` is a TERMINAL ledger value resident in the lx2160a
     silicon export only, never the platform-neutral catalogue (D2);
     evidence is structural (DPAIOP-I1 + witnessed open-refusal), never
     fabricated captures; `unreachable` rows have no runtime rollback —
     dispositions, not routes (Migration Plan). All 8 dpaiop verbs stay
     encoded in the typed sums (undercounted-verbs gate).
  4. The dpaiop split at the honest-evidence boundary (D3):
     create/destroy/open/get_api_version flip on refusal differentials;
     get_attr/get_sl_version/get_state/close take `unreachable`.
  5. Two sittings split by CLASS (D5); dprtc destroy is the final act
     with the closing reboot; S2 gated on S1 banked + 6.3 offline
     re-proof. The 0x8 dpdbg second-create refusal is the calibration.
  6. The 0x6↔errno mapping is UNWITNESSED BY DESIGN and banked as a
     finding (D6, docs/findings/mc-status-errno-witnesses.md);
     0x8↔ENAVAIL is precedented. A finding demanding the 0x6 witness
     be "fixed" into a verdict re-litigates.
  7. The rescan hal-write rides this change (D7, ruling R-3.7-2, bead
     teb.14): FslMcSysfs bus write, restool-routed path DELETED.
  8. OUT of scope by scoping record: dpdbg dump/set (future
     debug-facility row, portal-native day one), tier-C intent
     constructs (no dpci pseudo-link, no dpdmai DMA-offload), VFIO
     consumer rig (all 36 verbs kernel-ioctl-allowlist ACCEPTED;
     ADR-0004 §8 fence holds).
  9. Register-sweep dispositions are answered-by-sitting |
     moot-by-construction | trigger-anchored by a STATED CONDITION,
     never a roadmap number (D9) — a finding proposing "#14 will cover
     it" phrasing re-introduces what the sweep removed.
  10. ROADMAP "Restool endgame": quality debts listed NON-GATING with
      their existing bead homes — deliberately not gates.
  11. The three rev kills are recorded burned revs with fixes landed
      and beads closed (lvt1.24/.25/.26); re-reporting them duplicates
      the record. Per stop-after-repeated-same-class-kills, the class
      analysis is on the beads.
  12. The two fixup commits await USER autosquash (fix-and-amend rule
      satisfied); confirming their content is in scope, demanding the
      squash is not.
  13. The design Open Question (token-0 dpaiop get_api_version probe
      outcome) was WRITTEN as banking either way without changing
      specs/approach/tasks — locate the banked outcome; absent prose
      updating the question is only a finding if the outcome is
      unrecorded, not because the question section survived.
  14. Vacuity rulings are PRE-RULED per family (dpaiop tap-witnessed
      refusal-only; dprtc/dpdbg degenerate singleton read-back) and a
      missing ruling refuses the sitting — the lint's shape is a spec
      decision, not reviewable taste.
  15. All protected decisions of prior epic reviews (mc-portal-backend's
      25 grounding items, portal-carried-surface rulings R-3.7-1..3,
      interface-descriptor-ir's 16, and earlier) bind this review
      exactly as before. Board evidence archives OUTSIDE the checkout
      (~/dpaa2-board-evidence, paths stamped in records); the repo
      carries conclusions and committed scripts, never dumps. Committed
      generated suite scripts are never regenerated in place.
- **Pre-logged carries** — the passes CONFIRM, locate precisely
  (file:line or bead id), and disposition rather than re-discover:
  (1) Epic bead `lvt1` OPEN with all 27 children closed — confirm
  nothing else rides it; main loop closes it at archive.
  (2) The two pending fixups 19ee9ec/f10cb12 — confirm each is a pure
  stamp/record amendment to its target (615eb3a / c87647a) and nothing
  in the review's conclusions depends on the squash landing.
  (3) The ledger end-state claim "zero restool rows" (93b3806) —
  re-derive from the compiled-sum check, never trust the commit body.
  (4) The design Open Question (protected item 13) — name where the
  token-0 probe outcome banked (S2 corpus capture file exists:
  capture-refusal-probes-portal-dpaiop-api-version-token0.mc).
  (5) The USER-NAMED MANDATE sweep: every claim in the registers,
  findings doc, ledger evidence, and ADR-0026 amendment that rests on
  READING SOURCE (MC firmware docs, kernel source, restool source,
  DPAA2UM tables) must name its witness — a register row, a banked
  sitting, or a calibration re-proof. 516d3df ("the tap's source-read
  claims enter the register") is the in-change precedent; sweep for
  claims that SKIPPED that discipline. A source-read claim whose
  witness is "the source says so" alone is a real finding.
  (6) Deferral ledger: quality debts the ROADMAP endgame names as
  non-gating must each map to a real open bead; a named debt with NO
  bead is a finding. Known open deferral beads from prior reviews (2ft,
  c76, djr, t4s, 6h9, v9g, cwn, flx, …) absorb matching leftovers —
  passes name the bead per leftover; a leftover with NO bead is a real
  finding.
- Gates recorded green at the seals (commit bodies): quality-floor.sh
  end-to-end at 8.4 (5efcf68), strict openspec validate, D15
  byte-differential replay before board contact (be20862), S1/S2
  pre-run record commits (eebf6ef, 324b9ad) per
  board-suite-commit-before-run. Pass 1 re-runs the offline set and
  records headline counts.
- The two spec deltas: `mc-backend` (130 lines), `mbt-harness` (101
  lines). Every scenario claims an executing check — Pass 3 names it
  per scenario (fixture, lint, test, gate step, or banked sitting
  record); for one-time proofs (board confirmations) the banked verdict
  row.
- Out of scope: trace-consolidation content (archived at its own
  review); the banked capture corpora content (judged at their
  sittings); re-running board suites (offline verification only); push
  policy and the origin divergence; `.beads.gate.lock`,
  `.claude/agents/`, `models/helpers/__pycache__/`, `tmp/` untracked
  entries (session tooling / user record); beads Dolt sync mechanics;
  everything prior epic reviews already judged that this change did not
  touch.

## Passes

### Pass 1 — Residue, deferrals, and verify re-run
Agent: Explore (medium). Budget ~40k. Runs first; feeds the other three.
Re-run every offline verify obligation: `scripts/checks/quality-floor.sh`
end to end; `cargo test` workspace headline counts (name any non-green
suite); `pnpm openspec validate tier-c-families --strict` (or the
repo-idiomatic invocation). Sweep the change-touched files for
scaffolding: `todo!`, `unimplemented!`, `dbg!`, `#[allow(dead_code)]`,
commented-out code, and stale wording predating the late rulings — any
text claiming a tier-C family still routes restool in production, any
text claiming the rescan still spawns restool, any surviving
"restool-backed" present-tense claim for a flipped row. Confirm by
`git status` the tree is clean apart from the four named untracked
entries. Locate the six pre-logged carries precisely (file:line or bead
id) and classify each. Confirm the change added no unmarked
`ponytail:`-class simplification. Verify both fixup commits' content
matches carry 2's description (one-line stat each).

### Pass 2 — Wire vocabulary, typed shapes, and backend soundness
Agent: software-architect. Budget ~70k. After Pass 1; parallel with 3/4.
Scope: `crates/dpaa2-hal/` delta (families/ six new sums, ledger schema
`unreachable` gating, FslMcSysfs rescan write, catalogue), `crates/
dpaa2-trace/` delta (decode vocabulary), `crates/dpaa2-api/` delta
(tier-C read faces), `crates/dpaa2-mc/` delta (CreateShape/Probe/
WireRead variants, portal_backend routing arms, ledger projection,
probe acts), `data/dpaa2/` residents + `_fixtures/`. Mandates:
(a) **Closed vocabulary by construct**: the six new sums follow the
sealed-family idiom exactly (a non-whitelisted id unrepresentable; the
sweep enumeration total — a verb cannot exist unswept); all 8 dpaiop
verbs encoded including the four `unreachable` ones; the odd version
nibbles (dpdmai.create v3 0x90e3, dpdcei.get_attr v2 0x42,
dpdmai.get_attr v3 0x43) cross-checked against the catalogue by unit
test, and every verb's command word tested, not sampled.
(b) **Typestate law on the new shapes**: Dpci(Priorities) options-less
with the asymmetric pair refused AT THE TYPE (locate the refusing
construct and its test); Dpdmai demands explicit operands with no path
reaching MC defaults; Dprtc/Dpdbg singletons with dpdbg root-pinned and
id 0 marshalled; the tier-C Probe/WireRead faces behave identically on
both backends (contract tests), dpci link-state/peer-attr projecting
restool's info field-for-field.
(c) **Ledger + `unreachable` integrity**: the schema refuses an
`unreachable` row without structural-evidence ids and refuses the value
in the platform-neutral catalogue (both fixtures exist and fail for the
right reason); the cargo check re-derives rows from compiled sums; the
end state re-derived (carry 3) is exactly: zero restool rows, 4
`unreachable`, the rest portal; evidence ids on every flipped row
resolve to real banked records; the projection drift check skips
`unreachable` rows for the right reason (a4df48f) and the rev1-kill fix
(c152650) carries its offline regression.
(d) **Rescan hal-write (D7)**: the primitive is typed and policy-free
in hal, policy stays in mc; no production code path references restool
for rescan (grep-proof); kernel-control tests cover the write.
(e) **Refusal-differential verdict under rule 6**: the verdict logic
compares at TAP level with the inferred-status cross-check — the engine
inference is checked, never trusted; the 6.3 offline re-proof against
the banked 0x8 calibration exists as a replayable test; twin-side
discipline (the harness re-derives the verdict it replays); errno
corpus rows for the expected refusals present, with the 0x6 row marked
unwitnessed, not promoted.

### Pass 3 — Spec/docs alignment
Agent: spec-align. Budget ~60k. After Pass 1; parallel with 2/4.
Scope: `openspec/changes/tier-c-families/{proposal,design,tasks}.md`,
the two spec deltas vs shipped code; the ADR-0026 amendment;
`docs/ROADMAP.md` Restool endgame + row 13; `docs/baseline/` six family
registers + mc-ioctl-policy; `docs/findings/mc-status-errno-witnesses.md`.
Verify every scenario of both deltas names its executing check and that
check exists and runs — name the fixture, lint, test, gate step, or
banked sitting record per scenario; for one-time board proofs name the
banked verdict row. Verify design.md reads as a coherent end-state
(the Open Question per protected item 13). Verify the ADR-0026
amendment is atemporal, cites stable IDs only (no commit hashes), and
states BOTH the residence rule (silicon export only) and the
structural-evidence requirement. Verify the registers: exactly one
disposition per unknown, each answered-by-sitting disposition naming
its sitting, no disposition by roadmap number (protected item 9).
Verify the ROADMAP endgame matches the scoping record (three rows,
debts non-gating with bead homes — feed carry 6 to synthesis). Verify
the findings doc presents 0x6 as unwitnessed with its raw-frame
citations. Run the USER-NAMED MANDATE sweep (carry 5) over all these
docs: flag every source-reading claim lacking a named witness.
Disposition Pass 1's doc-side hits.

### Pass 4 — Campaign evidence integrity (board record)
Agent: software-architect. Budget ~60k. After Pass 1; parallel with 2/3.
Scope: `models/board/` delta — V-TIERC-S1-1, V-TIERC-S2-1, V-HAL-1
(script, intent, records), VERDICTS.json rows, README ledger rows,
evidence/tier-c-s2-2026-12-01.record.txt, the S1/S2 corpus captures,
`data/dpaa2/lx2160a/` evidence ids, and the capture-tap change
(d9bc40c, 6.0) from the verify side. Mandates:
(a) **Flip evidence walks**: for each flipped row (dpci, dpdcei,
dpdmai, dpdbg, dpaiop refusal-four, dprtc, dpmng) walk the ledger
evidence ids to real artifacts — offline byte-diff rows, the banked
sitting verdict citing raw frames, the flip commit. Name any signal
satisfied only by prose. The four `unreachable` rows cite DPAIOP-I1 +
the witnessed open-refusal — confirm both resolve.
(b) **Tap referee honesty (D6 + 6.0)**: the kprobe/kretprobe tap emits
the firmware-written STATUS (not the user-buffer echo); the parser
replays the new program's output unchanged; the offline test shows a
refused pair reaching a witnessed refusal verdict; S2 verdicts cite tap
frames, and the engine's inferred status was cross-checked, with the
rev2-kill fix (6225a86) pinned by a regression.
(c) **Schedule and gate honesty**: the S2 script is gated on S1
evidence banked (the gate refuses when absent — locate the refusing
check); nothing is scheduled after the dprtc destroy; the record shows
unbind → portal destroy → read-back absent → closing reboot restoring
dprtc.0; S1 closed census-clean with the stray-dpdbg preflight real.
(d) **Restool-absent acceptance (V-HAL-1)**: the execve-tap record
shows zero restool spawns across converge/observe/teardown; the
restool-absent precondition is checked by the script, not asserted by
prose; the archived record is complete (all steps' outputs present or
their absence explained in the record).
(e) **Named unknowns stay unknowns**: the 0x6 mapping stays a finding;
the token-0 probe outcome banked (carry 4); the vacuity rulings
rendered as rulings (a refusal-only suite admitted ONLY for dpaiop, the
degenerate singleton read-back ONLY for dprtc/dpdbg); scripted-operator
rule — every operator act in S1/S2/V-HAL-1 is a committed script
archiving its record, no pasted command lists.

## Ordering

1 → {2, 3, 4 concurrent} → synthesis. Pass 1's classification feeds all
three: 2 judges code/data hits, 3 dispositions doc hits, 4 judges
board-record hits. Passes 3 and 4 jointly own the user-named mandate
(carry 5): 3 sweeps the prose, 4 verifies the witnesses exist.

## Report schema (every pass; include verbatim in each pass prompt)

One finding per row, no essays:
**ID** (PASSn-Fm) · **file:line** (absolute) · **category** (stale / dead /
duplicate / constraint-hole / equivalence-break / guard-drift / leak —
logic on the wrong side of the sans-io or authored/generated seam /
doc-drift / simplify) · **superseded-by** (task number, bead comment, or
commit that made it stale — MANDATORY for stale claims; a staleness claim
without a superseding event is dropped) · **severity** (breaks-a-claim /
misleads-a-reader / carries-cost) · **disposition** (delete / amend /
fold / new ADR note / follow-up bead) · **verification** (exact
grep/command/test confirming the fix).
Duplication findings cite BOTH sites (file:line pairs) and state the fold
mechanism plus readability cost in one line — remembering the protected
deliberate shapes (hand-authored restool arms beside macro-generated
portal arms, per-family encoder repetition keeping vendor citation
anchors).
Fixed footer: what was read, what was deliberately not read, open
questions.

## Synthesis mandate (change-judge, ~50k)

Deduplicate and rank findings across passes (1 and 3 share doc-side
hits; 2 and 4 share the evidence/data seam); drop unanchored staleness
claims and any finding that "fixes" a protected decision (the fifteen
grounding items and everything prior reviews protected); deliver:
1. The merged findings ledger, most severe first, with dispositions —
   the six pre-logged carries MUST each appear with a final disposition
   (confirmed-fix-worthy → bead shape, or recorded-acceptable → where
   recorded).
2. A verdict on the core promise: does the ledger hold zero
   restool-production rows with every flip an authored row citing
   evidence that resolves, the four `unreachable` rows gated on
   structural evidence, all 36 verbs encoded in closed sums, and the
   restool-absent acceptance a real archived record — yes or no,
   evidence rows.
3. A verdict on evidence honesty and the user-named mandate: did every
   flip pass a gate whose artifacts exist; was every refusal verdict
   tap-refereed; does every source-reading claim name its witness; do
   the rule-6 self-application checks (offline re-proof, twin-side
   re-derivation, schema refusal fixtures) actually execute at HEAD —
   yes or no, evidence rows.
4. Proposed follow-up work as bead-shaped items (title + why +
   acceptance) for a just-in-time openspec change — the review itself
   changes nothing. Candidates to judge, not rubber-stamp: any evidence
   id that does not resolve; any source-read claim without a witness;
   any constraint hole Pass 2 finds; whether the V-HAL-1 acceptance
   deserves a repeatable offline replay check.
No guidelines deliverable. At most nominate a rule amendment if a
finding shows an existing rule failed to prevent a defect (candidate:
the rev1 kill — LEDGER_PROJECTION missing tier-C restool rows shipped
through sealed groups with green gates; judge whether the projection
drift check's scope rule should have caught it before a board rev
burned).

## Budgets

P1 40k · P2 70k · P3 60k · P4 60k · synthesis 50k ≈ 280k total across 4
pass agents + judge. A pass exceeding ~1.5x its budget stops and
reports partial.
