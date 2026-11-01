# Proposal

## Why

The engine resolves observed board rows to planned constructs by first-label-match at
every resolution site, while the project's own identity law — the ADR-0015 decision-9
ladder, already implemented in `dpaa2-api/src/plan/matcher.rs` and modeled in
`models/intent/match.qnt` — is consumed only by the verify crate. The two have drifted:
any intent that places two same-label dpnis in one container (a software-fabric
forwarder's wire-owner rows, or co-located restricted tenants carrying Attach,
WireMember, Downlink, or Link constructs — eight such shapes compile today) converges on
run 1 by luck and never reaches a fixpoint again: population errors on the second
member's reconnect, the links pass returns a false `RewireRefused`, and the dry-run
shows the same false refusal (bug dpaa2-controlplane-chn, confirmed by a two-run engine
test). The defect class is structural, not local: six resolution sites re-implement a
cut-down ladder with no ambiguity rung, and nothing — no test, no lint, no conformance
bond — requires them to agree with the matcher. This change routes all engine row
resolution through one extended matcher, model-first, and installs the mechanisms that
make the drift impossible to reintroduce silently.

## What Changes

- `models/intent/match.qnt` grows the composite-key ladder: object identity distinct
  from construct name (N rows may carry one name), container scoping, a peer rung (the
  wired end generalizes the decision-9 anchor), an injective label pass, and a
  per-(family, container, label) collision policy — fungible-assign or refuse — with
  directed runs witnessing selection, traversal, and rejection. The model leads; no
  Rust resolution behavior lands before its Quint twin.
- `plan/matcher.rs` twins the extended model under the existing replay bond
  (`intent_identity_props.rs`, `model:replay`), keeping the pairing check green.
- Engine resolution sites route through the matcher, family by family — links
  (`connect.rs::link_edge_plan`), population (`populate.rs::planned_link_peer`,
  `plan_child_population`), switch/demux peer resolution (`resolve_switch_peer`,
  `root_fabric_dpnis` materialization), container maps (`plan_consumer_convergence`
  vs the engine `children` maps, which today disagree on duplicates), and the
  prune membership censuses. Each step carries conformance tests; the chn two-run
  test (in-tree, deliberately failing) flips green at the links step.
- Collision policies settle as behavior: co-located same-construct shapes refuse at
  compile (a new intent refusal); environment-made duplicate labels (dprc, dpsw,
  dpdmux) refuse at match with the ambiguity rung instead of today's silent
  first-match; structurally indistinguishable rows of one construct assign
  injectively within a run. **BREAKING** for intents that relied on the compiling
  co-located shapes — none converge correctly today.
- A quality-floor lint bans label-lookup resolution (`find(label`-class patterns)
  outside the matcher seam, so a new ad-hoc site fails at commit time, not at audit.
- The label contract is reaffirmed, not changed: the label carries the bare construct
  name — one dimension of the composite key, never an encoding of the whole key.

## Capabilities

### New Capabilities

(none — row resolution is existing reconciler behavior getting a single lawful seam)

### Modified Capabilities

- `reconciler`: the re-association requirement extends from edited-intent pairing to
  all engine row resolution — composite key (anchor/peer > container > label >
  config read-back) through one definition site, injective within a run, with typed
  ambiguity refusals replacing silent first-match.
- `intent-compiler`: co-located same-construct shapes (two tenants in one container
  carrying dpnis of the same construct) become a compile-time refusal.
- `formal-models`: `models/intent/match.qnt` carries the composite-key ladder with
  multiplicity, the peer rung, injectivity, and collision-policy verdicts, plus the
  directed runs and witnesses that make selection, traversal, and rejection checkable.
- `mbt-harness`: the replay/pairing bond covers the extended matcher surface (twin-side
  verdict re-derivation per house rule 6).

## Impact

- Code: `crates/dpaa2-api/src/plan/{matcher.rs,connect.rs}`,
  `crates/dpaa2-mc/src/populate.rs`, `crates/dpaa2-tools/src/engine.rs` (links,
  switches, demuxes, containers, prune), `crates/dpaa2-config` refusals,
  `models/intent/{match.qnt,observed.qnt,edits.qnt}`, `models/intent` witnesses,
  `scripts/checks/` (the new lint), `crates/dpaa2-verify` pairing/replay tests.
- Process: bead dpaa2-controlplane-chn transfers into this change as the links-step
  carrier and remains the roadmap-#10 gate blocker (bead b70); the gate does not wait
  for the remaining families, which land in parallel with #10.
- Out of scope, recorded with revisit triggers in the design doc: Verus/kani-style
  in-code proof of the ladder (reconsider if a model↔code divergence class survives
  the lint), and any persisted or host-side identity mechanism (rejected on the
  three-way-reconciliation argument).
