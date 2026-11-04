# Tasks

## 1. The model leads (design D3)

- [x] 1.1 Extend `models/intent/observed.qnt` and `match.qnt`: object identity
  distinct from name (N rows per construct), container on both sides, the peer
  rung beside the anchor rung, label passes scoped to (family, container) and
  injective through `acc.used`, ambiguity keyed per (family, container, label),
  leftover rung rendering the D5 collision policies. Verify:
  `pnpm model:typecheck` and `quint test` via `pnpm model:test` green.
- [x] 1.2 Directed runs witnessing the three arms — selection (peer rung beats
  `pickMinId`), traversal (two edges, two rows, no shared claim), rejection
  (config-differing collision refuses) — plus `edits.qnt` same-construct-sibling
  and co-location perturbations with named witnesses. Verify:
  `pnpm model:all:intent` green and `pnpm model:coverage` counts the new
  witnesses.
- [x] 1.3 Commit the chn stage-1 two-run engine test `#[ignore]`d with an
  annotation naming this change and task 4.2 (the un-ignore site). Verify:
  `cargo test --workspace` green with the test ignored; quality floor green.

## 2. The Rust twin (design D3, replay bond)

- [x] 2.1 Extend `plan/matcher.rs` to twin the 1.1 relation — container and
  peer in `Observed`/`CompiledObject`, injective scoped label passes, collision
  verdicts — keeping the staged API shape. Verify: `cargo test -p dpaa2-api`
  green.
- [x] 2.2 Extend the bond: `intent_identity_props.rs` properties over the new
  rungs and a parser-skipping frozen-trace leg that reaches them, grown from
  the extended model (the scenario pairing check pairs corpus files only and
  is not this bond). Verify: `pnpm model:replay` green; a deliberate
  rung-order mutation fails a property and the new trace leg (checked
  locally, not committed).

## 3. Compile refusals (design D4, RC rows)

- [x] 3.1 The co-located same-construct refusal in the refuse set, named per
  the intent-compiler delta: one uniform rule — per construct, dpni rows
  (wire-owner rows included) group by owning tenant's container; two or more
  tenants in one group refuse. Covers Attach, WireMember, Downlink, and Link
  carriers across co-located tenants, the holder↔drawer hairpin link, and the
  member co-located with its own forwarder; the forwarder's own multiplicity
  stays compiling. Verify: refusal unit tests over the audited shapes — five
  refuse (rows 5, 7, 10 both forms, 12), three compile (rows 6, 8, 11), and
  the single-tenant self-link refuses as `LinkSelfLoop` alone (row 4
  impossible by construction).

## 4. The links step — the chn carrier (design D5 rows 3, 4, 8, 9)

- [x] 4.1 Route `connect.rs::link_edge_plan` end resolution and
  `populate.rs::planned_link_peer` through the matcher verdict (peer rung +
  injective claim); single definition site, no pass-local label scan remains in
  either. Verify: `cargo test -p dpaa2-api -p dpaa2-mc` green.
- [x] 4.2 Un-ignore the chn two-run test; it passes: two members pair to
  distinct rows, re-run plans nothing. Conformance twin for the links pass per
  the mbt-harness delta (pairing re-derived against `match_board`). Verify:
  `cargo test --workspace` green; close bead dpaa2-controlplane-chn — gate
  bead b70's chn blocker clears here.

## 5. Switch, demux, and container sites (design D5 rows 6, 11, 14, 15, 16)

- [x] 5.1 `resolve_switch_peer`, `plan_switches`, `plan_demuxes`, and the
  `root_fabric_dpnis` pending/materialize pair resolve through the matcher;
  duplicate-label dpsw/dpdmux rows surface the ambiguity refusal. Verify:
  conformance twins per pass; directed engine tests on duplicate-label
  fixtures.
- [x] 5.2 Container resolution unified: `plan_consumer_convergence` and the
  engine `children` maps take one verdict; a duplicate-label dprc fixture
  refuses identically at every site (today they disagree). Verify: directed
  test proves both sites return the same named refusal.
- [x] 5.3 Settle the design open question: prune membership censuses (row 13)
  route through the matcher or keep `label_membership`, decided with 5.1/5.2
  evidence and recorded in design.md. Verify: decision recorded; affected
  tests green either way.

## 6. The door locks (design D6)

- [x] 6.1 Collision corpus in the standing conformance matrix: the audited
  collision shapes as refusal rows, the WireOwner shape as a convergence row
  (coordinates with bead v8n's matrix — extend, don't fork). Verify: matrix
  green; removing the 4.1 peer rung locally fails the WireOwner row.
- [x] 6.2 Quality-floor lint banning label-lookup resolution outside
  `plan/matcher.rs`, landing after 5.x so the tree is already clean. Verify:
  `scripts/checks/quality-floor.sh` green on the tree; a planted
  `find(label`-style scan in a pass fails it. (Landing the lint surfaced the
  one site 4.1 under-enumerated — `populate.rs::plan_child_population` — which
  migrated through the pairing projections before the lint wired in.)
- [x] 6.3 Docs settle: ADR-0015 amendment (composite key, peer rung,
  fungibility contract, collision policies — atemporal form), the D7
  Verus/kani revisit note where ambivalent findings live, ROADMAP entry.
  Verify: docs build; ADR cites spec/bead IDs only, no commit hashes.

## Workflow follow-up

- Archive via /opsx:archive once 1–6 seal; bead chn closes at 4.2, not at
  archive — gate b70 does not wait for groups 5–6.
- Bead v8n's non-collision matrix may land before or alongside this change;
  6.1 extends whatever corpus v8n left.
