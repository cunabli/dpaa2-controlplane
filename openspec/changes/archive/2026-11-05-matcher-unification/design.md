# Design

## Context

See proposal.md for motivation. The constraints that shape the approach:

- An MC object exposes exactly these board-observable facts: family + ordinal,
  container membership, its connections, one 15-byte label, and config read-back.
  Ordinals are reused and are not identities (ADR-0010). The engine is
  level-triggered with no persisted state: every run rebuilds the
  intent-construct ↔ board-row association from these facts alone.
- The identity ladder already exists twice: `models/intent/match.qnt`
  (`matchRelation`: anchor rung, two label passes, ambiguity refusal, leftover
  rung, `pickMinId` tie-break) and its Rust twin `plan/matcher.rs::match_board`,
  bonded by `model:replay` — frozen-trace replay plus the
  `intent_identity_props.rs` properties. (The scenario pairing check,
  `models/helpers/intent-pairing.py`, pairs scenario files with their TOML
  twins; it holds no rung names and is not part of this bond.) Its only
  consumers are verify-crate tests.
- Engine resolution sites re-implement first-label-match independently:
  `connect.rs::link_edge_plan` (`end` closure), `populate.rs::planned_link_peer`
  and `plan_child_population`, `engine.rs::resolve_switch_peer`,
  `root_fabric_dpnis` materialization, `plan_switches`/`plan_demuxes`, the
  `children` container maps, and `dprc.rs::plan_consumer_convergence` — the last
  two disagree with each other on duplicate labels (first-match vs last-insert).
- The model's `CompiledObject` assumes one object per construct name. Derivation
  breaks that assumption: a software-fabric forwarder owns one WireOwner dpni per
  member (all labelled with the fabric name), and `Tenant::container()` co-locates
  restricted tenants, so Attach, WireMember, Downlink, and Link rows can collide
  in one container too. Construct names are one namespace across families
  (cross-family `DuplicateName`), so collisions exist only *within* a construct's
  own rows or across co-located tenants carrying the same construct.
- Bug evidence: the two-run engine test
  `sw_fabric_two_members_pair_distinct_rows_and_rerun_is_a_fixpoint`
  (dpaa2-controlplane-chn) — run 1 converges by luck (both rows created fresh),
  run 2 never converges: population errors reconnecting the second member's row,
  the links pass returns a false `RewireRefused`, and `plan_links` shares
  `resolve_link_edge`, so the dry-run reports the same false refusal.

## Goals / Non-Goals

**Goals:**

- One definition site for row resolution, model-first: Quint states the ladder,
  `matcher.rs` twins it, the engine consumes it. Selection, traversal, and
  rejection are each named, witnessed, and replayed.
- The drift class becomes mechanically unrepresentable: a new ad-hoc
  label-lookup site fails the quality floor; a behavioral divergence fails the
  replay bond or the conformance matrix.
- Every collision shape that compiles today gets a settled verdict: refuse at
  compile, refuse at match, or converge via injective assignment — never a
  silent wrong pick.

**Non-Goals:**

- No persisted or host-side identity mechanism (state files, UUID registries,
  udev/xattr properties, network namespaces): each converts the two-way
  intent↔board reconciliation into a three-way one whose third party can diverge
  silently (hand-run restool, DPL reload, ordinal reuse). Rejected on principle,
  not cost.
- No label format change. The label carries the bare construct name — the one
  identity dimension not derivable from structure. Encoding derived dimensions
  into the label (composite/URN/compressed forms) stores what the board already
  shows: a cache that goes stale on rewire or config change and then needs an
  arbitration rule against the structure it mirrors; the 15-byte `set-label` cap
  (ADR-0015 d13) and operator readability both bind. Owner-qualified labels
  (`construct@tenant`) are rejected on the same grounds even though the owner
  is non-derivable under co-location: they fund only the co-located rows this
  change refuses at compile while retiring no ladder rung (WireOwner rows
  share one owner, so row 8 keeps the multiset; rows 14–16 are
  operator-written duplicates regardless of format), they push identity into
  the least-authoritative observable (anchor-above-label, ADR-0015 d9), and
  they buy a two-dimension rename/migration arbitration matrix plus a
  fleet-wide joint name-length budget.
- No in-code proof system (Verus, kani) in this change — see decision D7.
- The #10 portal transport is untouched; this change runs beside it.

## Decisions

### D1 — Identity is a composite key of board observables, per construct row

Resolution is a lookup on the key tuple, evaluated in precedence order:
**anchor/peer wire > container > label > config read-back**. On a
fresh board the order collapses to container > label > config; the wire becomes
the stable discriminator from the first connect on. This is ADR-0015 decision 9
("anchor first, hardware label second") generalized: the wired peer *is* an
anchor, and `matcher.rs` already holds the precedent (`ConfigFacet::Link{ends}`
distinguishes parallel links by where they land).

Alternatives considered and rejected:
- **Unique label per row** (fabric+peer): overflows the 15-byte cap, amends the
  ADR-0015 d9/d13 label contract, and churns every existing board (prune and
  re-create of correctly converged rows).
- **Ordinal/position mapping**: position is not a hardware identity (ADR-0015
  d5) and breaks after partial creates.
- **External identity** (persistence, UUIDs, namespaces): see Non-Goals.

### D2 — Indistinguishable rows are interchangeable: a normative guardrail

When the full key collides — rows of one construct in one container, identical
config, unwired — the remaining choice is semantically arbitrary: any injective,
within-run-stable assignment is correct, and the first connect promotes the
chosen pairing into an observable anchor. This is a published contract, not a
discovered fact: it extends ADR-0010's disclaimer to consumer bets on the
ordinals of objects the control plane has not yet wired (a VPP allowlist or udev rule keyed
on `dpni.N` before the fabric converges is outside the contract). Truly fungible
*families* (the dpio/dpbp/dpcon/dpmcp pools) remain count censuses and never
enter the matcher; for every other family, fungibility is only this degenerate
collision tail.

### D3 — The matcher is the single seam; the model leads

`models/intent/match.qnt` changes first, in house style:

- `Observed`/`CompiledObject` gain `container` and `peer` (the wired end's key)
  and an object identity distinct from `name`, so N rows may carry one name.
- A **peer rung** lands after the anchor rung. The **label pass scopes to
  (family, container) and claims injectively** through the existing `acc.used`.
- The ambiguity verdict keys per (family, container, label) instead of per
  family. Singleton-family duplicates refuse at the stage-0 duplicate refusal,
  before any config is read; the existing leftover rung carries only the
  fungible-assign arm and the config-differing `Ambiguous` arm. `pickMinId`
  stays the deterministic tie-break inside a fungible class.
- Directed runs witness the three arms by name: selection (the peer rung picks
  the wired row over a lower-id free row), traversal (injectivity: two edges,
  two rows, no shared claim), rejection (collision with differing config
  refuses). `edits.qnt` gains the same-construct-sibling and co-location
  perturbations with witnesses, under the existing `identityLaws` +
  `convergeIdempotent` fixpoint.

`matcher.rs` then twins the extension under the replay bond, and the engine
sites consume `match_board` (or a thin per-pass projection of its `MatchPlan`)
family by family. `match.qnt` stays simulator-run (`pnpm model:*`, never bare
quint); no Apalache marking is added.

### D4 — Collision policies, settled per table row

- **Co-located same-construct shapes refuse at compile** (new refusal beside the
  software-fabric self-member refusal): nothing in the intent vocabulary needs
  two tenants in one container carrying one construct's rows, no shape converges
  correctly today, and a compile refusal makes the invalid topology
  unrepresentable instead of matched heroically. The rule is uniform: per
  construct, every dpni row maps to its owning tenant's container (the
  forwarder's wire-owner rows included); a (construct, container) group held
  by two or more tenants refuses, naming the construct and the tenants. This
  covers table rows 4, 5, 7, 10, 12 — the two-tenant same-container link
  (co-location leaves ownership board-unobservable: container, label, and
  peer coincide; the hairpin topology is recovered structurally by un-pooling
  the drawer, row 3) and the member co-located with its own forwarder (the
  owner row and the member row share container and label, wired to each
  other).
- **Environment-made duplicates refuse at match**: duplicate-label dprc, dpsw,
  or dpdmux rows take the ambiguity verdict (today: silent, and for dprc two
  sites disagree on which row wins). Refusal names the rows; the operator
  resolves what the board cannot disambiguate. Rows 14, 15, 16. These families
  hold one row per construct by construction, so a (family, container, label)
  duplicate is environment-made whatever the config read-back says: equal-config
  duplicates refuse identically — the fungible arm is reserved for the rows D5
  marks F, never reached by a singleton-by-construction family.
- **Single-tenant multiplicity assigns injectively** (WireOwner, row 8): equal
  config by construction, the peer rung decides once wired. The same-container
  link has no lawful instance: a single tenant's self-link refuses as
  `LinkSelfLoop`, and the two-tenant form is the row-5 compile refusal — row 4
  is impossible by construction.
- **Empty-label rows stay exempt** (DPL/foreign), matching the prune census
  posture.

### D5 — The identity-key table is the normative artifact

One row per (family, origin, placement) the engine re-associates. Dimensions:
**A** dpmac anchor · **C** container · **L** label · **P** wired peer ·
**S** switch/demux port index · **K** config read-back. Policies: **I**
impossible by construction · **F** fungible, assign injectively within the run ·
**RC** refuse at compile · **RM** refuse at match. In the key order column,
dimensions are listed in narrowing order within the row's shape; rung
precedence is D1's.

| # | construct (family, origin, placement) | key order | policy |
|---|---|---|---|
| 1 | dpni, Port, root (kernel-terminated) | A | I |
| 2 | dpni, Port, child | C > L (A confirms) | I |
| 3 | dpni, Link end, ends in distinct containers | C > L > P | I |
| 4 | dpni, Link end, both ends one container | — (single tenant: `LinkSelfLoop`; two tenants: row 5) | I |
| 5 | dpni, Link, co-located holders | — | RC |
| 6 | dpni, Attach (hw fabric), tenant alone | C > L (S at dispatch) | I |
| 7 | dpni, Attach, co-located tenants | — | RC |
| 8 | dpni, WireOwner, forwarder container | C > L > P > K | F |
| 9 | dpni, WireMember, member alone | C > L > P | I |
| 10 | dpni, WireMember, co-located members or a member co-located with its forwarder | — | RC |
| 11 | dpni, Downlink, consumer alone | C > L (S at dispatch) | I |
| 12 | dpni, Downlink, co-located consumers | — | RC |
| 13 | dpni, undeclared root (prune census) | L membership, multiset-safe | n/a |
| 14 | dprc, tenant container | L; board duplicate | RM |
| 15 | dpsw, root | C > L; board duplicate (K never arbitrates) | RM |
| 16 | dpdmux, steering tenant's container | C > L; board duplicate (K never arbitrates) | RM |
| 17 | dpmac | hardware id | I |
| 18 | dpbp/dpio/dpcon/dpmcp pool rows | count census (never matched) | F |
| 19 | dpseci, child | C > L > K signature multiset | F / refuse-unobservable |
| 20 | dprtc, root singleton | — | I |

Row 13 keeps `label_membership` and never routes through the matcher: the
prune census asks whether any declared construct covers an observed row — a
membership test over the declared set, not an attribution — so it names no
single row to act on and there is no pick to get wrong. Pairing it instead
would turn unpaired surplus rows of a declared label (the lawful fungible
multiset, row 8) into prune candidates, trading multiset safety for a
destructive misfire. The quality-floor lint (D6) bans first-match resolution
scans, not membership tests. Row 13 never surfaces to that lint; its named
exemption is `classify_container` (the row-13 membership reasoning applied to
dprc containers), the declared-label census `plan_prune` runs over the
undeclared-container prune set, which no D5 row covers.

The S dimension is not a matcher rung: the switch or demux port index is not
board-observable from the dpni side (`dprc_get_connection` returns the peer
object with no interface index), so rows 6 and 11 resolve C > L under the
injective claim — unique under policy I — and the port index stays a
dispatch-time structural input.

Deviating sites today (all converge on the matcher through this change): rows
3/8/9 (`link_edge_plan`, `planned_link_peer`), rows 6/11 (`resolve_switch_peer`,
`root_fabric_dpnis` materialization), row 14 (`plan_consumer_convergence` vs the
`children` maps), rows 15/16 (`plan_switches`/`plan_demuxes` first-match). Row
19 (`judge_dpseci`) is the closest existing instance of "assign within equal
keys, else refuse" and is the style precedent.

### D6 — Anti-drift mechanics (how this stays fixed)

Four independent tripwires, cheapest first:

1. **Quality-floor lint**: label-lookup resolution patterns (`find(label`-class,
   `labeled(`-first-match) are banned outside `plan/matcher.rs`; the lint lands
   *last*, after the final family migrates, and then locks the door.
2. **Replay bond** (exists, extends): `match.qnt` ↔ `matcher.rs` under
   `model:replay` — frozen traces replayed with twin-side verdict
   re-derivation plus the `intent_identity_props.rs` properties; the trace
   corpus grows whenever the generating model grows, so the bond reaches
   every rung the relation carries.
3. **Per-family conformance tests**: each migration step asserts the pass's
   resolution equals `match_board`'s restriction for that family — trivial to
   state once there is one seam.
4. **Collision corpus in the conformance matrix** (bead v8n): the matrix gains
   the compiling collision shapes as refusal rows and the WireOwner shape as a
   convergence row. The standing lesson applies: fixtures must model boards
   where the identity assumption does *not* hold, or the gate proves nothing.

### D7 — In-code proof is a recorded option, not a dependency

Verus (SMT-checked Rust) would eliminate twin drift by construction but costs
invasive annotations through trait-heavy generic code, a pinned toolchain, and
team ramp — to protect a property D6 pins mechanically. Kani (bounded MIR model
checking) is the lighter candidate if drift resurfaces. Disposition: revisit if
a model↔code divergence class survives the D6 lint and bond — that event, not a
date, is the trigger.

## Risks / Trade-offs

- [Matcher generality vs pass-local reads: routing every pass through
  `match_board` could re-read board state the pass already cached] → the engine
  consumes the matcher through the existing cache seams (`LinkPoolCache`-style
  rows); the matcher stays pure over observations the pass already holds.
- [RC refusals reject intents that compile today] → none of those shapes
  converge correctly today (run-2 refusal or silently missing rows), so the
  break trades a wrong convergence for a named refusal; the refusal text names
  the co-located tenants.
- [chn's failing test sits in-tree until the links step] → it is committed
  `#[ignore]` with an annotation naming this change, un-ignored by the links
  task; the gate bead (b70) tracks chn, not the whole change.
- [The dprc duplicate disagreement (row 14) is load-bearing somewhere
  unnoticed] → the RM verdict lands with a directed test on a duplicate-label
  board fixture before the container sites migrate.
- [Model surface grows; simulator time increases] → `match.qnt` stays
  simulator-only with scoped runs; no Apalache marking.

## Migration Plan

Strictly model-first, then inside-out; each step leaves the tree green:

1. `match.qnt` + `observed.qnt` + `edits.qnt` extension with directed runs and
   witnesses (`pnpm model:all:intent` green).
2. `matcher.rs` twins it; replay bond and pairing check green.
3. **Links step** (the chn carrier): `link_edge_plan` + `planned_link_peer`
   resolve through the matcher; the chn test un-ignores and flips green;
   bead chn closes; gate b70 unblocks.
4. Compile refusals (RC rows) in `dpaa2-config`/`dpaa2-api` refuse set.
5. Switch/demux sites (rows 6, 11, 15, 16), then containers (row 14) with the
   RM verdicts.
6. Conformance matrix gains the collision corpus (coordinates with bead v8n).
7. The quality-floor lint lands and locks the seam.

Rollback: each step is a sealed commit; reverting a step restores the prior
first-match behavior for exactly that family (the seams are per-pass).

## Open Questions

None standing. The row-13 question (prune membership censuses) is settled
under D5: `label_membership` stays, as a membership test the matcher's
attribution semantics would make less safe. It never reaches the D6 lint; the
lint's allowlisted exemptions are `classify_container` and the dpseci signature
census.
