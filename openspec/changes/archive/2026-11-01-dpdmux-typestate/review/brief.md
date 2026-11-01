# Review brief: dpdmux-typestate epic

Slug: `dpdmux-typestate` (bead epic dpaa2-controlplane-17y, roadmap
#12). Reviewed span: commits 0f29796..898b278 on main — 0f29796 is the
spec-init, then 32 execution commits all carrying a
`Change: dpdmux-typestate` trailer; ONE interleaved commit from another
change sits inside the span (2b2c40e, `Change: adr-0002`, the model
ladder split into per-scope rows — out of scope here) and NO `fixup!`
commits survive: the amendment trail was autosquashed by the user
(2026-10-31 and 2026-11-01); the root demux-consumer dpni creation fix
(converge_links/LinkSlot::CreateRoot) and the cap_stop bounded
CMD==RSP drain fix live inside their sealed commits — a finding
treating a squashed amendment as undocumented churn is a false
positive. Epic beads: 30 closed (17y.0–.29 incl. the pull-ins .25/.26/
.28/.29 and the ckx carry), 17y.27 settled by user ruling and recorded
in ADR-0022, epic 17y itself open until archive. Tasks 24/24 ticked.
Net epic size (trailer commits only): crates 64 files +8,754/−470;
models non-corpus 35 files +2,621/−158 plus 22 re-frozen trace files
and a 7-file ~93.6k-line verbatim `.mc` capture corpus under
`models/board/V-DPDMUX-4/corpus/` that NO pass reads (banked encode
fixtures for #10 — presence and README citation are checkable, content
is not reviewable text); openspec 14 files +1,320/−41; docs 6 files
+143/−18 — ~2.4x plan-rollback's crate delta, same four-pass shape.
Mechanical lint findings are NOT the target. Targets: the change's
core promise (the shared uplink as a typed intent construct — two
knobs, everything else derived with rule provenance; the
steering-owner/method matrix as type law with restool never an owner;
the two edge rows typed with their board-settled reification policies;
invalid demux topology unrepresentable; convergence idempotent and
level-triggered with admission priced per steering regime including
the MC-global bp row), the model↔Rust isomorphism of the dpdmux family
and amended dpmac alphabet (ADR-0002 law), sans-io discipline across
the shim/plan/engine/CLI growth including the ckx lift, suite quality
of the two sittings, and doc/spec alignment including the five ADR
amendment sites.

## Grounding facts (verified 2026-11-01, re-verify only if main moved)

- Commit order (task-ordered, subjects abbreviated): 0f29796
  (spec-init), bf87aa7 + 6249793 (1.x ckx lift: WirePlan wire class;
  link end census beside plan_wire), 52b164c + 90dd691 + 7d3748a +
  e56b556 (2.x models: dpdmux matrix/census/reset facet;
  edge rows typed destroy-only; mux-fed dpmac peer + scoped
  inheritance; Apalache marks + frozen ITF + COVERAGE DPDMUX-I1..I8),
  d0fd0ac + 4a4c86c + ca491a6 + 77a9bce (3.x intent: two-knob
  construct + derivation; typed refusals; config parse; 17y.25
  raise-the-bar spec amendment — a USER call, pre-4.x), 5988781 +
  3bc513c + 2519b6d + fe3ad53 (4.x api: matrix unrepresentable at
  compile; one ordered MuxPlan, edges never disconnect; UplinkHeld
  model twin; mux-fed port face), 6147f5d + c8ebf25 + 02acc86 +
  492a89a (5.x mc: shim inside the pinned surface; census face
  admission; honest option-bit read-back; endpoint connect by name),
  80bb92d + 7f0ad62 + e78db8b (6.x tools: honest demux/mux-fed
  display; ensure consumes the plan; dry-run story), 29ee6ac +
  f4fbe14 (7.x: dispatch row Execute by rows alone; admission prices
  the companion per regime), 64ac332 (8.1 MBT twins + edge-refusal
  traces), d29cdcd (8.2 discovery suite rendered), 51443b8 (9.1
  verdict: severed-witness upgrade), 1ee7273 (17y.26: global bp row
  pricing), 2e051bd (17y.29: evb literals in the board-facts pin
  scan), 33dbf99 (17y.28: MuxStep::PlugDemux + prune_demuxes), aada443
  (8.3 witness suite rendered), 2a5f170 (9.2 witness PASS banked),
  898b278 (10.1 docs close-out + the 17y.27 deferral).
- **Board outcomes are recorded facts** — findings contradicting them
  are false positives. **V-DPDMUX-3 rev 1** (discovery, run twice,
  PASS 4/4 + hook 2/2 both runs, 2026-10-31): the uplink disconnects
  CLEANLY from the bare-name demux end, both ends reading back free →
  the uplink row upgraded to severed-witness; a downlink accepts a
  cross-container dpni with the uplink populated, issued at the root
  ancestor; the V4 create pad is accepted; a demux create draws the
  MC-global bp row 63→62, returned on destroy. **V-DPDMUX-4 rev 1**
  (witness, structural PASS, 2026-11-01): MC accepts a plugged-dpni
  downlink connect — order create → uplink → downlinks → plug
  board-proven, no deferred-plug rework; evb binds netdevs within the
  first 20 s poll with NO dprc sync (the suite's explicit sync stays
  as fallback, never asserted necessary); idempotence hitless (re-run
  plans nothing); teardown byte-clean container census; ledger bp
  63→59→62, swpch.2wq 112→95→96, mcp 203→183→183 — 35 grow-only
  root-pool objects standing (ADR-0020, matches admission draws dpbp 1
  / dpcon 16 / dpmcp 18) plus a 2-mcp portal burn; 7 verbatim `.mc`
  captures banked (the step-0 capture truncated at recorder SIGINT
  stays local, deliberately unbanked). Baseline facts (pre-change,
  final): V-DPDMUX-1 (clean uplink connect on `.0`; dpaa2_evb bound
  with a single own-container dpmcp companion), V-DPDMUX-2 rev 1–5
  (MC 10.39 accepts a dpni on uplink AND downlink and cannot
  disconnect it from any end — both interfaces accept-then-
  un-disconnectable; the model keeps `legalPorts` ahead of the
  firmware, ADR-0009).
- **Deliberate decisions findings must not "fix"** (each recorded in
  the design, an ADR, or the bead trail):
  1. The steering matrix: kernel-evb is the ONLY witnessed convergence
     target; DPDK-CUSTOM is typed but unwitnessed, riding the #10/#13
     consumer rig (design D2; COVERAGE DPDMUX-I1) — a finding
     demanding a DPDK witness or deleting the typed face contradicts
     the dpsw design-D6 dead-code law.
  2. VEB pinned (`BRIDGE_EN`); VEPA and a downlink MAC override have
     NO spelling — revisit entries in ADR-0013 §10 (no-driving-
     consumer rule). A finding proposing either knob contradicts it.
  3. Edge law: downlink destroy-only (V-DPDMUX-2); uplink
     severed-witness (V-DPDMUX-3 rev 1); a dpni on the uplink refused
     at compile though the firmware accepts it (ADR-0009). The
     severed-witness UPGRADE mid-change (9.1) is the recorded
     design-D3 condition firing, not churn.
  4. No uplink re-home: a held uplink refuses `UplinkHeld`
     (destroy-and-recreate the remedy); the uplink connect is
     unjournaled and the pre-existing-demux rollback gap is ACCEPTED —
     ADR-0022 consequences bullet, settled bead 17y.27. A finding
     demanding the journal row, the McControl disconnect verb, or the
     re-home step contradicts the ruling; its carrier is the named
     uplink re-home revisit trigger.
  5. Companion: 1 dpmcp in the demux's OWN container on kernel bind,
     zero on DPDK claim; ls-addmux's root-container dpmcp is a
     recorded defect, never an oracle (DPDMUX-I5/I6); `custom_key_size`
     never sent (the API-6.11/V5 gate).
  6. `vdpdmux4_intents.rs` pins a field-for-field COPY of the engine's
     r1 intent (private, cfg(test), updated by hand when R1 changes) —
     a deliberate offline operand pin, not duplication to fold.
  7. The flat results evidence layout (`results/V-DPDMUX-3-rev1`, no
     nesting) is a USER ruling and stays; evidence dirs are untracked.
  8. The fresh-board dry-run exiting nonzero at demux planning is a
     FILED pending-verdict bead (cross-family with dpsw, title
     "fresh-board dry-run previews pending"); the 8.3 staging gate
     deliberately RECORDs that exit code and never gates on it.
  9. The cap_stop bounded CMD==RSP drain fix lands only in
     V-DPDMUX-4's driver; V-DPSW-5's copy of the old idiom is left
     untouched (archived change, user's call) — not a duplication
     finding.
  10. ADR-0001 C2 cites design D5 (dpdmux-typestate), deliberately NOT
      the intent-compiler spec's "design D6" wording — this change's
      D6 is census discipline; the unwitnessable-knob law is dpsw's D6.
      CHANGELOG.md is cliff-owned and untouched by design.
  11. All protected decisions of prior reviews (plan-rollback,
      orchestration lineage, dpsw lineage, and earlier) bind this
      review exactly as before.
- **Pre-logged carries** — the passes CONFIRM, locate precisely
  (file:line), and disposition rather than re-discover: (1) the
  2026-10-31 fixture-masking audit beads, already FILED and scheduled:
  6pd (P2: the root Attach dpni has no creating pass in
  converge_links — real intents hit it), v8n (P2: standing conformance
  gate — every intent shape reifies on an unseeded fake twice;
  riders: the fake's create_dpdmux_in builds no detail, the Dprtc
  dispatch quirk, create-without-prune asymmetries), chn (P2:
  software-fabric same-label row resolution, needs a two-run
  confirming test), ovn (P3 board question) — passes locate the code
  sites and judge whether the beads' scopes still match the sealed
  shape, they do NOT re-file them; (2) the dropped recording.rs
  comment pointer (the ADR-0022/17y.27 decision has no code-side
  breadcrumb at `contract/recording.rs`'s design-D3 anchor because the
  comment-density lint refuses comment-only Rust diffs — judge whether
  it should ride the next code change); (3) pre-existing bare
  references that trip only the edit-time anchored-refs lint:
  ADR-0013 L531 ("task 3.1") and L664 ("task 3.4"),
  `board_artifacts.rs` ~L193 ("task 4.1") — pre-existing, bead 9ig
  exists for the class; (4) the step-0 truncated capture: the banked
  corpus is 7 files while the suite has more steps — is the gap
  recorded reader-visible where #10 will look (README/corpus notes);
  (5) `openspec validate` long-requirement warnings (cosmetic vs
  split, judge).
- Gates recorded green at the seals (Pass 1 re-runs the offline
  ones): workspace tests incl. the dpdmux MBT twins and edge-refusal
  traces under `traces/families/dpdmux/edges/` (frozen,
  `model:freeze-dpdmux`), vdpdmux4_intents offline operand pins,
  board_artifacts floor 21→28, quality floor, `sh -n` + shellcheck on
  the board suites, `openspec validate dpdmux-typestate` valid with
  recorded warnings.
- Out of scope: the `.mc` corpus content (presence + citation only);
  re-running board suites; `results/` evidence dirs (untracked,
  operator-owned); the interleaved 2b2c40e (adr-0002's own trail);
  the ioctl portal transport (roadmap #10); VPP integration;
  `.beads.gate.lock` and `.claude/agents/` untracked entries (session
  tooling); everything prior epic reviews already judged that this
  change did not touch.

## Passes

### Pass 1 — Residue, deferrals, and verify re-run
Agent: Explore (medium). Budget ~40k. Runs first; feeds the other three.
Re-run every task-level verify obligation checkable offline:
`cargo test --workspace` headline counts (name any suite not green),
the Quint gate (`pnpm model:typecheck`; `model:test` if runtime
allows), the COVERAGE ledger lint, `sh -n` on
`models/board/V-DPDMUX-3/V-DPDMUX-3.sh` and
`models/board/V-DPDMUX-4/V-DPDMUX-4.sh`, and
`scripts/checks/quality-floor.sh`. Verify the deferral promises point
at their carriers: DPDK-CUSTOM witness → design D2/COVERAGE + #10/#13;
VEPA + downlink MAC → ADR-0013 §10 entries; uplink re-home + journal
gap → ADR-0022 consequences bullet + bead 17y.27; the resetable-mask
CANNOT → the ioctl-portal trigger; the fresh-board dry-run exit → the
filed pending-verdict bead. Sweep the epic-touched files (NOT the
corpus) for leftover scaffolding: `todo!`, `unimplemented!`, `dbg!`,
`#[allow(dead_code)]`, `#[ignore]`, commented-out code, and stale
wording predating the late answers — an "un-disconnectable uplink"
claim predating 9.1's severed-witness upgrade, a "conservative
destroy-only uplink" claim outside the one annotated task row, a
deferred-plug or sync-required claim predating 9.2. Locate the five
pre-logged carries (grounding) precisely (file:line) and classify
each. Confirm the epic added no unmarked `ponytail:`-class
simplification.

### Pass 2 — Isomorphism and the matrix/edge/census law
Agent: software-architect. Budget ~90k. After Pass 1; parallel with 3, 4.
Scope: `models/families/dpdmux.qnt`, `models/families/dpmac.qnt` (the
amendment), `models/core/connect.qnt` (the two edge rows,
`edgeDestroyOnly`, the severed-witness upgrade), the orchestration
model's dpdmux rows, `traces/families/dpdmux/**`, COVERAGE
DPDMUX-I1..I8 rows; `crates/dpaa2-api/src/families/{dpdmux,dpmac}.rs`,
`crates/dpaa2-api/src/plan/dpdmux.rs`, `plan/connect.rs` (the ckx
lift), the admission rows (companion per regime + global bp),
`crates/dpaa2-api/src/intent/{derive,refuse}*` for the construct, and
`crates/dpaa2-verify/tests/{orchestration_replay,admission_oracle}.rs`
plus the dpdmux MBT twins. Four mandates:
(a) **The matrix as shipped**: `MatrixLaw`/`SteeringOwnerOperatesMethod`
vs `mux_method_of`/`steering_owner_of` and the compile-time
unrepresentability — can any Rust path construct an owner/method
pairing the model forbids (restool as owner, DPDK with a kernel
method); classify-refusal mapping both sides.
(b) **The edge law**: `legalPorts`/`edgeDestroyOnly`/
`edgeDemandsSeveredWitness` vs `reification_policy` and `MuxStep`
(no disconnect variant; `UplinkHeld` refusal; plug-last ordering;
prune_demuxes) — any edge transition representable on one side only;
the severed-witness upgrade present in model, Rust, AND twins.
(c) **Rule 6 self-application**: the converged-intent fixpoint tests
and `check_pair` verdict re-derivation genuinely re-derive over the
dpdmux traces (edge-refusal traces trace-reached, not
structure-trusted); name every dpdmux model action/invariant with no
replayed trace.
(d) **Census and admission**: the model's dpdmux census/companion
rows vs `plan_admission` (1 dpmcp kernel / 0 DPDK; the global bp row
with its V-DPDMUX-3 63→62 evidence); the aged-board fixture rule
(a non-fresh census fixture exists for the new admission rows —
the b4c precedent).

### Pass 3 — Architecture, sans-io discipline, and code quality
Agent: software-architect. Budget ~90k. After Pass 1; parallel with 2, 4.
Scope: `crates/dpaa2-mc/src/*` dpdmux surface (create/destroy/info
parse, SIGABRT avoidance — never drives S_VLAN or unknown manip,
destroy read-back convergence, endpoint connect by name),
`crates/dpaa2-api/src/core/engine*` + `converge_demuxes` +
`converge_links`/`LinkSlot::CreateRoot` (the squashed root-consumer
fix), the WirePlan wire-class ride and the lifted end-census seam (the
ckx opener — did the lift leave one seam or two), `contract/recording.rs`
(connect_demux_port unjournaled — the design-D3 anchor),
`crates/dpaa2-tools/src/{engine,render,main}*` (status --detail demux
row display-only; dry-run story; the shared-uplink pass as ensure's
one recipe), `crates/dpaa2-verify` suite rendering for V-DPDMUX-3/4
(`render.rs` contracts, board-facts pins incl. dpaa2_evb +
netdev_basenames, `vdpdmux4_intents.rs`),
`models/board/V-DPDMUX-{3,4}/*.sh` + `intent-shared-uplink.toml`.
Four mandates:
(a) **Sans-io discipline**: judgment (matrix, derivation, refusals,
edge law, admission) lives in dpaa2-api; policy (retry, tolerance,
error mapping, SIGABRT avoidance) in dpaa2-mc; the shell composes —
no second decision layer in tools, nothing leaked into dpaa2-hal.
(b) **Plan honesty**: MuxPlan is one ordered recipe (companion →
create → uplink → downlinks → plug) matching the board-proven order;
prune_demuxes takes one down completely; dry-run tells exactly the
story ensure executes; the UplinkHeld/Drift refusal voices are typed
and tested.
(c) **Suite quality**: V-DPDMUX-3 and V-DPDMUX-4 against the
board-suite protocol (ADR-0003: repo-root cd, total-deny self-check,
runtime-derived counts, EXIT-trap teardown — armed AFTER the staging
gate in V-DPDMUX-4, exit-2 precondition skip, PASS/FAIL face log);
the staging gate parses ONLY dry-run admission lines; the netdev
bind is poll-then-sync-fallback never sync-asserted; offline pins
(vdpdmux4_intents, render-contract greps) pin what the scripts
actually run; the cap_stop bounded drain.
(d) **Reuse and the established voices**: the demux display row,
dry-run table rows, refusal renders, and census judgments reuse the
established seams (dpsw/dpni precedents); nothing reimplements a
helper; name any unmarked cut corner.

### Pass 4 — Spec/docs alignment
Agent: spec-align. Budget ~80k. After Pass 1; parallel with 2, 3.
Scope: `openspec/changes/dpdmux-typestate/{proposal,design,tasks}.md`,
the TEN spec deltas under `specs/` vs shipped code (intent-compiler's
raised scenarios — the 17y.25 amendment — explicitly: unrepresentable
pairing, 'Every derivable pairing is operable', the no-MAC-slot law
and 'no spelling' scenario); `docs/adr/0013-*.md` (sixth construct +
derivation + §10 entries), `docs/adr/0022-*.md` (both dpdmux rows,
the no-re-home bullet), `docs/adr/0001-*.md` C2 scoping,
`docs/baseline/dpdmux.md` (unknowns #1/#2 dispositions, the two
deferred controls answered, ledger lines) vs the sitting verdicts;
`models/board/README.md` V-DPDMUX-3/4 ledger rows and VERDICTS vs
tasks.md groups 8/9 — the records tell ONE story (baseline
un-disconnectable → discovery clean-disconnect upgrade → witness
structural PASS → close-out); `docs/ROADMAP.md` row #12 vs what
shipped; the task-2.2 supersession note; COVERAGE DPDMUX rows vs the
model. Verify the capability claims in proposal.md are each true as
shipped (the matrix IS compile-checked; derivation IS fully
provenanced; dry-run DOES preview the pass; admission DOES price both
regimes and the global row — offline evidence). Verify no doc still
claims the uplink is un-disconnectable (outside recorded history),
speaks a downlink MAC, or promises the DPDK witness this side of
#10/#13. Disposition pre-logged carries (3)(4)(5) and Pass 1's
doc-side hits.

## Ordering

1 → {2, 3, 4 concurrent} → synthesis. Pass 1's classification feeds
all three: Pass 2/3 judge code hits, Pass 4 dispositions doc hits.

## Report schema (every pass; include verbatim in each pass prompt)

One finding per row, no essays:
**ID** (PASSn-Fm) · **file:line** (absolute) · **category** (stale / dead /
duplicate / iso-violation / guard-drift / twin-drift / leak — logic on the
wrong side of the sans-io seam / doc-drift / simplify) · **superseded-by**
(task number or commit that made it stale — MANDATORY for stale claims; a
staleness claim without a superseding event is dropped) · **severity**
(breaks-a-claim / misleads-a-reader / carries-cost) · **disposition**
(delete / amend / fold / new ADR note / follow-up bead) · **verification**
(exact grep/command/test confirming the fix).
Duplication findings cite BOTH sites (file:line pairs) and state the fold
mechanism plus readability cost in one line — remembering the protected
deliberate duplications named in grounding (the vdpdmux4_intents operand
pin and the V-DPSW-5 cap_stop idiom above all).
Fixed footer: what was read, what was deliberately not read, open questions.

## Synthesis mandate (change-judge, ~60k)

Deduplicate and rank findings across passes (Passes 1 and 4 will both
find doc-side hits; 2 and 3 both touch the plan/admission seam); drop
unanchored staleness claims and any finding that "fixes" a protected
decision (the eleven grounding items, the board outcomes, the
autosquashed amendment trail, and everything prior reviews protected);
deliver:
1. The merged findings ledger, most severe first, with dispositions —
   the five pre-logged carries MUST each appear with a final
   disposition (confirmed-fix-worthy → bead shape, or
   recorded-acceptable → where recorded).
2. A verdict on the change's core promise: is an invalid demux
   topology unrepresentable (matrix, edge law, derivation refusals);
   does the engine converge the shared uplink idempotently in the
   board-proven order with honest dry-run and display faces; is the
   create priced on both admission regimes and the global bp row —
   yes or no, evidence rows.
3. A verdict on ADR-0002 compliance: is the shipped dpdmux/dpmac
   surface structurally isomorphic to the model (matrix, edge rows,
   census, the severed-witness upgrade on both sides), and is rule 6
   (fixpoint + verdict re-derivation) genuinely self-applying over
   the dpdmux traces — yes or no, evidence rows.
4. Proposed follow-up work as bead-shaped items (title + why +
   acceptance) for a just-in-time openspec change — the review itself
   changes nothing, and the already-filed audit beads (6pd, v8n, chn,
   ovn, the fresh-board dry-run bead) are confirmed/rescoped, never
   duplicated. Candidates to judge, not rubber-stamp: the dropped
   recording.rs breadcrumb; the step-0 corpus gap's visibility for
   #10; the long-requirement validate warnings; any Pass 2 finding on
   a model action with no replayed trace.
No guidelines deliverable. At most nominate a rule amendment if a
finding shows an existing rule failed to prevent a defect (candidate:
the fixture-masking class that produced beads 6pd/v8n shipped through
sealed groups with green gates — v8n's standing conformance gate IS
the proposed structural fix; judge whether its scope as filed would
have caught 6pd and chn, or needs widening).

## Budgets

P1 40k · P2 90k · P3 90k · P4 80k · synthesis 60k ≈ 360k total across
4 pass agents + judge. A pass exceeding ~1.5x its budget stops and
reports partial.
