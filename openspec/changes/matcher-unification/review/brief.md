# Review brief: matcher-unification epic

Slug: `matcher-unification` (carrier of bead dpaa2-controlplane-chn, the
b70 gate blocker; coordinates with bead v8n). Reviewed span: commits
a13e7a8..11f28e4 on main — a13e7a8 is the proposal commit, then 28
execution commits; SIX interleaved commits from sibling beads sit inside
the span between 25775a9 and ca29a22 (fd2fcc8 `v8n`'s conformance matrix,
4a513af/641fea0/2896ff4 `eim`'s preview Pending rows + ADR-0023,
b70faa5/cfd610b `9sm.3`'s prune_family — out of direct scope here, but
5.1's resolve_switch_peer consumes eim's Pending contract and 6.1 extends
v8n's matrix, so their seams are in scope where this change touched
them). The earlier arc (tasks 1.1–4.2) was REBASED by the user after
sealing: hashes in session memories are stale, subjects survive; NO
`fixup!` commits remain in the span — a finding treating the rebase as
undocumented churn is a false positive. Tasks 14/14 ticked. Bead chn
CLOSED at task 4.2 (the two-run test un-ignored and green); no epic bead
exists — tasks.md is the tracker. Net change size (29 change commits):
dpaa2-api 10 touches +1,188/−180; dpaa2-tools 13 +1,116/−210;
dpaa2-verify 8 +574/−6; dpaa2-mc 3 +156/−33; models 16 +484/−102 (plus
frozen traces editsKeySweep1-3, editsDupSweep1); openspec 27 +762/−48;
scripts 3 +83/−0; docs 3 +88/−5. Offline-only change: NO board sittings;
every gate is offline and was recorded green at each seal (quality-floor,
`cargo test --workspace`, `pnpm model:replay`, `pnpm model:coverage`).
Mechanical lint findings are NOT the target. Targets: the change's core
promise (one definition site for row resolution — the model states the
composite-key ladder, `plan/matcher.rs` twins it, every engine pass
consumes it; the drift class mechanically unrepresentable via the
label-lookups lint, the replay bond, and the perturbed conformance
matrix; every collision shape carrying a settled verdict — refuse at
compile, refuse at match, or converge injectively, never a silent wrong
pick), the model↔Rust isomorphism of the extended relation, sans-io
discipline across the api/mc/tools consumption, and doc/spec alignment
including ADR-0015 decisions 15–18.

## Grounding facts (verified 2026-11-04, re-verify only if main moved)

- Commit order (task-ordered, subjects abbreviated): a13e7a8 (proposal),
  25775a9 (1.3 chn test banked `#[ignore]`d), ca29a22 + 34d1fda (1.x
  model: composite key, peer rung, scoped injective label passes,
  collision verdicts; directed runs + sibling/colocate perturbations),
  1612420 + fd84d57 + 4b1f008 + 9d97b91 (2.x: match_board twins the
  ladder; replay seams default old traces; driftPeer + editsKeySweep1-3
  frozen, seeds 14/715/750; bond props + intent_key_replay leg), 389eed0
  + 255482c + 4f4a27a + e5fb286 (3.1: co-located same-construct compile
  refusal, uniform (construct, container) tenant-grouping rule,
  wCoLocatedConstruct), 65eae1a + c57d8ce + 5a1853b (4.1: pair_link_ends
  projection; observe_link_census + planned_link_peer through the
  pairing; LinkPoolCache memoizes one pairing per pass, link fixtures
  un-pooled off the banned row-4 shape), 1d5e95d (4.2: chn un-ignored +
  green — the last failure was the FakeBackend's missing VFIO bind
  read-back, fixed via matrix::with_board_only_read_backs; conformance
  twin links_pass_pairing_is_the_relation_restricted; bead chn closed),
  bd4a2a0 + 4252944 + 47d33e9 + 101b3f9 + 2b0f227 (5.1: spec decision —
  singleton-family equal-config duplicates refuse, K never arbitrates,
  S not a rung; match.qnt stage-0 duplicateRefusals + edits.qnt
  duplicateRow/resolveDuplicate + editsDupSweep1 seed 8 + wBoardDuplicate;
  duplicate_refusals twin + pair_fabric_dpnis + pair_singletons; bond
  property + twin-side board_duplicate re-derivation; the four fabric
  sites + plan_links dry-run through one cached pairing,
  ambiguity_refusal renderer, conformance twins, duplicate-label dpsw +
  dpdmux directed tests), 84fb496 + 9a96379 (5.2: pair_tenant_containers;
  children_of replaces eight last-insert maps + the dprc.rs first-match;
  one identical refusal at five sites, directed test), d3c8774 (5.3
  decision: row 13 KEEPS label_membership), cab94e8 (6.1: matrix
  converges_after/refuses_after perturbed-board runners; WireOwner
  fresh + rewired rows; dprc/dpsw/dpdmux duplicate rows; RC rows cite
  the 3.1 tests), 55e355f + 27708c1 (6.2 part 1: the lint surfaced
  plan_child_population's first-match — a LIVE fresh-board bug, two
  same-label rows in one child both claimed the first observed row;
  migrated TDD with sw_fabric_owner_own_child_two_members fresh +
  rewired matrix rows and swap_br_wires), e6602e4 (6.2 part 2:
  label-lookups.sh wired into quality-floor after shellcheck; cfg(test)
  blocks skipped by brace depth; test-lints.sh self-test), 11f28e4 (6.3:
  ADR-0015 decisions 15–18 + Verus/kani revisit trigger + ROADMAP row 3).
- **Recorded mutation outcomes are facts** — findings contradicting them
  are false positives: removing the peer rung from claim_rows fails
  links_pass_pairing_is_the_relation_restricted AND
  sw_fabric_owner_two_members_rewired (the failure surfaces in the
  population pass as a reconnect Backend error, not as the links pass's
  RewireRefused — either is a run-2 non-convergence only the rung
  prevents); the fresh-board WireOwner row stays green under that
  mutation (fresh boards never exercise the rung — that is WHY the
  perturbed runners exist, design D6 point 4); a planted `find(label`
  scan in plan_switches fails the floor; M1/M2/M3 bond mutations and a
  rung-order mutation were caught at the 2.2 seal.
- **Deliberate decisions findings must not "fix"** (each recorded in the
  design, an ADR, or a sealed commit message):
  1. Equal-config dprc/dpsw/dpdmux duplicates REFUSE; a K-carrying
     ConfigFacet variant was considered and REJECTED (the reconciler
     spec delta lists duplicate-label dpsw/dpdmux rows as a refuse class
     apart from config-differing collisions; design D4; ADR-0015 d17).
     A finding proposing K-arbitration for singleton families
     contradicts the settled spec.
  2. Owner-qualified labels (`construct@tenant`) REJECTED with grilled
     reasons in design Non-Goals; the label carries the bare construct
     name only. No persisted/host-side identity, no label format change.
  3. S (switch/demux port index) is NOT a matcher rung: no dpni-side
     read observes it (`dprc_get_connection` returns no interface
     index); rows 6/11 resolve C > L under the injective claim, the
     index stays a dispatch-time structural input (design D5 note;
     ADR-0015 d15).
  4. Row 13 (prune census) KEEPS `label_membership`: a membership test,
     not an attribution; pairing it would turn lawful fungible surplus
     (row 8) into prune candidates (design D5 settlement + Open
     Questions closure; task 5.3; lint allowlist entry 1).
  5. `judge_dpseci`'s label filter is the row-19 signature-multiset
     census, allowlisted with its reason (D5 names it the style
     precedent; lint allowlist entry 2).
  6. The rename-pass bound: a `renamed.from` labelling duplicate
     singleton rows binds the least handle in pass 2 — model and twin
     AGREE; recorded atemporally in ADR-0015 d17 as a bound of the
     rename pass. A finding calling it twin drift is false; whether it
     deserves a directed witness is a legitimate judgment call (carry 3).
  7. The refusal reaches the engine as `Error::Config` text through the
     ONE renderer `ambiguity_refusal` (SwitchPlan::PortOverflow
     precedent); the typed Ambiguity and rows exist up to
     pair_singletons. Keeping it text was a sealed minimal-diff
     acceptance; proposing typed SwitchVerdict/DemuxVerdict variants is
     a nomination for future work, not a defect.
  8. `edits.qnt` gates every perturbation on `resolveDuplicate` while a
     board duplicate stands: a refused converge leaves intent ahead of
     the board, so any other edit breaks the frame law (two
     counterexamples found at the 5.1 seal). Mirrors D4's "the operator
     resolves".
  9. `plan_links`' root-fabric dry-run check routes through the pairing
     although task 4.1/5.1 did not name it — accepted scope expansion so
     preview and ensure stay one authority (sealed in 2b0f227).
  10. tasks.md 4.1 under-enumerated `plan_child_population`; the 6.2
      tick records this in place. Not retroactive churn.
  11. The test-module children-map helpers (`observed_children`,
      `peers`, `links_pass_pairing`, `fabric_pass` in engine.rs tests)
      stay last-insert-wins on duplicate-free fixtures; the lint scopes
      to non-test code by cfg(test) brace depth INSTEAD of allowlisting
      them — oracles and fixture builders, not resolution sites.
  12. All protected decisions of prior reviews (dpdmux-typestate,
      plan-rollback, orchestration lineage, dpsw lineage, and earlier)
      bind this review exactly as before.
- **Pre-logged carries** — the passes CONFIRM, locate precisely
  (file:line), and disposition rather than re-discover:
  (1) `pair_fabric_dpnis` is reused for port dpnis in
  plan_child_population though its name and doc say "fabric-facing" —
  it is exactly the generic scoped label pass; judge rename vs re-doc.
  (2) `planned_link_peer` still builds its own link census per link end
  (its direct unit test relies on it), so a child with link ends builds
  the census once more than needed — extra reads only; judge folding it
  through the cached pairing vs leaving it.
  (3) The rename-pass bound (protected item 6): judge whether the bound
  needs a directed model run or Rust witness naming it, or whether the
  ADR sentence suffices.
  (4) A reported string-slots hit on `fn pool_row(ordinal: u32, label:
  &str)` in matcher.rs tests (came in with 4.1) — yet quality-floor ran
  green at every 5.x/6.x seal; reconcile (allowlisted? scoped out? the
  report wrong?) and disposition.
  (5) The label-lookups.sh awk cfg(test) brace-depth skip: a mid-file
  `#[cfg(test)] fn` or an external `mod compile_tests;` must not hide
  production code after it — the self-test covers three cases; judge
  whether the skip has an un-self-tested hole (e.g. nested test mods,
  `#[cfg(all(test, ...))]`).
- Gates recorded green at the seals (Pass 1 re-runs the offline ones):
  `cargo test --workspace` (dpaa2-api 523+, dpaa2-tools 204+ at last
  count), `pnpm model:typecheck` + `model:test` + `model:all:intent`,
  `pnpm model:replay` (frozen traces incl. editsDupSweep1),
  `pnpm model:coverage` (witnesses incl. wCoLocatedConstruct,
  wPeerDrift, wBoardDuplicate), `scripts/checks/quality-floor.sh` with
  label-lookups wired, test-lints.sh SELFTEST PASS, `openspec validate
  matcher-unification`.
- Out of scope: the six interleaved sibling-bead commits' own content
  (their changes were or will be reviewed on their own beads; only the
  seams this change consumes are judged); the #10 mc-portal-backend
  transport; re-running board suites (offline-only change); dpseci
  judgment internals beyond the allowlist entry; `.beads.gate.lock` and
  `.claude/agents/` untracked entries (session tooling); everything
  prior epic reviews already judged that this change did not touch.

## Passes

### Pass 1 — Residue, deferrals, and verify re-run
Agent: Explore (medium). Budget ~40k. Runs first; feeds the other three.
Re-run every task-level verify obligation checkable offline:
`cargo test --workspace` headline counts (name any suite not green),
`pnpm model:typecheck` (`model:test` if runtime allows),
`scripts/checks/quality-floor.sh`, the test-lints.sh self-test, and
`openspec validate matcher-unification`. Confirm the chn two-run test is
un-ignored and green and NO `#[ignore]` survives in the change-touched
files; sweep them for leftover scaffolding: `todo!`, `unimplemented!`,
`dbg!`, `#[allow(dead_code)]`, commented-out code, and stale wording
predating the late decisions — any "C > L > S" key-order claim outside
recorded history, any claim that K arbitrates a singleton duplicate, any
"excluded until 6.1" phrasing, any claim the matrix runs only fresh
boards. Verify the exemption/deferral pointers hold: the two lint
allowlist entries point at their recorded settlements (D5 row 13 /
task 5.3; D5 row 19), the Verus/kani trigger sits in ADR-0015's revisit
triggers as a condition, ROADMAP row 3 carries the hardening note.
Locate the five pre-logged carries (grounding) precisely (file:line) and
classify each. Confirm the epic added no unmarked `ponytail:`-class
simplification.

### Pass 2 — Isomorphism and the ladder/collision/bond law
Agent: software-architect. Budget ~90k. After Pass 1; parallel with 3, 4.
Scope: `models/intent/match.qnt`, `models/intent/observed.qnt`,
`models/intent/edits.qnt`, `models/traces/intent/**` (editsKeySweep1-3,
editsDupSweep1 and the pre-existing corpus), the model:coverage witness
ledger; `crates/dpaa2-api/src/plan/matcher.rs`;
`crates/dpaa2-verify/tests/{intent_identity_props,intent_key_replay,
intent_edit_replay}.rs`. Four mandates:
(a) **The ladder as shipped**: stage-0 duplicateRefusals →
anchor rung → peer rung → scoped injective label passes → ambiguity
keyed per (family, container, label) → leftover fungible/refuse arms
with pickMinId — rung for rung between `matchRelation` and
`match_board`; can any Rust path reach a verdict the model cannot, or
vice versa (SINGLETON_FAMILIES equal both sides; the exclusion and
`acc.used` claim discipline equal both sides).
(b) **The collision policy table**: each D5 row's policy (I/F/RC/RM)
reachable and correct on both sides; the RC rows refuse at compile
before the matcher ever sees them (tenant.rs rule); the RM rows refuse
at stage 0 configs-unread; row 8 assigns injectively and the first
connect promotes the pairing (the reconciler delta's fungibility
scenarios).
(c) **Rule 6 self-application**: intent_key_replay genuinely re-derives
verdicts twin-side (the board_duplicate refusal window; never
structure-trusted), the fixpoint laws (identityLaws, convergeIdempotent)
cover the new perturbations, and the frozen-trace corpus REACHES every
new rung and arm — name every model action, rung, or verdict arm with
no replayed trace (the rename-pass bound of carry 3 explicitly: does
any trace or directed run witness it).
(d) **Projection honesty**: pair_link_ends, pair_fabric_dpnis,
pair_singletons, pair_tenant_containers are thin restrictions of
match_board — no projection re-implements a rung or weakens a claim;
the conformance twins (links/switch/demux/children) assert restriction
equality, not a parallel derivation.

### Pass 3 — Architecture, sans-io discipline, and consumption quality
Agent: software-architect. Budget ~90k. After Pass 1; parallel with 2, 4.
Scope: `crates/dpaa2-tools/src/engine.rs` (resolve_switch_peer,
plan_switches, plan_demuxes, the root-fabric pending/materialize pair,
children_of, LinkPoolCache incl. `fabric`/`fabric_dpnis` and
invalidation, ambiguity_refusal, the matrix runners
converges_after/refuses_after and perturbations),
`crates/dpaa2-mc/src/populate.rs` (plan_child_population's two-group
split, planned_link_peer, judge_dpseci's allowlisted census),
`crates/dpaa2-api/src/plan/{dprc,connect}.rs` (plan_consumer_convergence
Result plumbing, link_edge_plan), `crates/dpaa2-api/src/intent/` 3.1
refuse set, `scripts/checks/label-lookups.sh` + quality-floor wiring +
test-lints.sh. Four mandates:
(a) **Sans-io discipline**: judgment (the relation, refusal verdicts,
the refuse set) lives in dpaa2-api; policy (census observation, error
mapping) in dpaa2-mc; tools composes — no second resolution layer
anywhere; the matcher stays PURE over observations the pass already
holds (no projection triggers new board reads; judge carry 2 here).
(b) **Cache and refusal honesty**: one pairing per pass, created rows
invalidate it; every site that can see a duplicate renders through
ambiguity_refusal so refusal text is one voice (the 5.2 five-site
directed test is the oracle); a refusal stops the pass before any
dispatch; the eim Pending contract survives 5.1 (an unobserved
container or no-row key is Pending, never a skipped edge or a refusal).
(c) **Matrix runner quality**: converges_after/refuses_after against
the matrix's standing discipline (fresh runners untouched, v8n rows
untouched); the perturbations (swap_root_wires/swap_br_wires,
duplicate_*) perturb through the fake's legitimate surface, not by
reaching into engine internals; refuses_after demands the SAME refusal
on both re-runs and zero dispatch after the perturbation.
(d) **Lint quality**: label-lookups.sh ban patterns vs the design D6
pattern class (any resolution-shaped label scan a future pass could
write that the regexes miss — `rfind`, `iter().rev().find`, a
two-variable equality, a `match` guard); the allowlist mechanism's
precision (file:fragment — can an unrelated line match); the cfg(test)
brace-depth skip (carry 5); shellcheck cleanliness; the self-test's
three cases vs the holes you find.

### Pass 4 — Spec/docs alignment
Agent: spec-align. Budget ~80k. After Pass 1; parallel with 2, 3.
Scope: `openspec/changes/matcher-unification/{proposal,design,tasks}.md`,
the FOUR spec deltas under `specs/` (formal-models, intent-compiler,
mbt-harness, reconciler) vs shipped code; `docs/adr/0015-*.md`
(decisions 15–18, the decision 9/11 in-place notes, the revisit
trigger), `docs/adr/0013-*.md` §5 (the 3.1 rule), ADR-0010 tie-in
claims, `docs/ROADMAP.md` row 3. Verify every reconciler-delta scenario
holds as shipped (the two WireOwner pairing scenarios, the fungible-swap
scenario, the duplicate-container coherent-refusal scenario, the
wired-peer-outranks-label scenario, the no-false-refusal preview
scenario — name the test or trace that witnesses each); the
intent-compiler delta's co-location scenarios against the 3.1 refuse
set; design.md's amendment trail is coherent end-state (D4's singleton
sentence, D5's corrected key orders and row-13/S notes, Non-Goals'
owner-qualified rejection, Open Questions closed) with NO contradiction
left between design.md, the deltas, and ADR-0015; tasks.md ticks tell
one story including the 4.1 under-enumeration note at 6.2. Verify the
ADR amendment is atemporal (no travel narrative outside Status), cites
only stable IDs (spec slugs, ADR numbers, bead IDs — no commit hashes),
and that no doc anywhere still claims S is a matcher rung, K arbitrates
singleton duplicates, or the label could carry an encoded key.
Disposition Pass 1's doc-side hits.

## Ordering

1 → {2, 3, 4 concurrent} → synthesis. Pass 1's classification feeds all
three: Pass 2/3 judge code hits, Pass 4 dispositions doc hits.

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
deliberate duplications named in grounding (the test-module children-map
helpers and the planned_link_peer census above all).
Fixed footer: what was read, what was deliberately not read, open questions.

## Synthesis mandate (change-judge, ~60k)

Deduplicate and rank findings across passes (Passes 1 and 4 will both
find doc-side hits; 2 and 3 both touch the projection/cache seam); drop
unanchored staleness claims and any finding that "fixes" a protected
decision (the twelve grounding items, the recorded mutation outcomes,
the rebased amendment trail, and everything prior reviews protected);
deliver:
1. The merged findings ledger, most severe first, with dispositions —
   the five pre-logged carries MUST each appear with a final
   disposition (confirmed-fix-worthy → bead shape, or
   recorded-acceptable → where recorded).
2. A verdict on the change's core promise: is row resolution one
   definition site (model leads, matcher.rs twins, every pass consumes;
   no pass-local label scan outside the two named censuses); does every
   collision shape carry its settled verdict with no silent pick; is
   the drift class mechanically unrepresentable (lint + bond + perturbed
   matrix, each proven by a recorded mutation) — yes or no, evidence
   rows.
3. A verdict on rule-6/bond compliance: is the shipped relation
   structurally isomorphic to the model (stage 0 through leftover arms,
   both directions), and do the fixpoint tests and twin-side verdict
   re-derivation genuinely self-apply over the grown trace corpus —
   yes or no, evidence rows; name any rung with no replayed trace.
4. Proposed follow-up work as bead-shaped items (title + why +
   acceptance) for a just-in-time openspec change — the review itself
   changes nothing. Candidates to judge, not rubber-stamp: the
   pair_fabric_dpnis name (carry 1); the planned_link_peer census fold
   (carry 2); a witness for the rename-pass bound (carry 3); the
   string-slots reconciliation (carry 4); any lint-skip hole (carry 5);
   typed switch/demux refusal verdicts replacing the Error::Config text
   (protected item 7's recorded nomination); any Pass 2 finding on a
   rung with no replayed trace.
No guidelines deliverable. At most nominate a rule amendment if a
finding shows an existing rule failed to prevent a defect (candidate:
task 4.1's under-enumeration shipped a live first-match bug past four
sealed groups with green gates until the 6.2 lint caught it — judge
whether "the lint lands last" should instead be "the lint lands FIRST
in report-only mode" as a standing pattern for seam-unification
changes).

## Budgets

P1 40k · P2 90k · P3 90k · P4 80k · synthesis 60k ≈ 360k total across
4 pass agents + judge. A pass exceeding ~1.5x its budget stops and
reports partial.
