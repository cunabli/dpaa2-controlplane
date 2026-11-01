# Tasks

## 1. Opener — the ckx lift (design D1)

- [x] 1.1 Reparent bead `dpaa2-controlplane-ckx` under this change's
      epic; move the wire disruption class onto `WirePlan` in
      `dpaa2-api` and make `render.rs` / `engine.rs` consume the carried
      class (no hardcoded `Class` per render arm). Verify: existing link
      dry-run snapshots unchanged; a grep shows no `Class::` literal in
      the wire render arms.
- [x] 1.2 Lift the link end-census judgment (two-rows multiset law,
      root-deficit-creates policy) out of `engine.rs` into `dpaa2-api`
      beside `plan_wire`, consumed by both engine and render paths.
      Verify: existing link/engine tests green; the judgment has exactly
      one definition site.

## 2. Model gate (ADR-0002: Quint first)

- [x] 2.1 Add `models/families/dpdmux.qnt`: the steering-owner/method
      matrix as type law (DPDMUX-I1), create ≠ manage (DPDMUX-I2),
      immutable cfg with `default_if` the sole exception (DPDMUX-I4),
      vendor-recipe refusal shape (DPDMUX-I6), census on the observable
      cfg signature with read-back-only convergence (DPDMUX-I7), and
      the reset facet with the conservative skip-mask parameter
      (DPDMUX-I3, design D8: unknown 2 unwitnessable). Verify: ladder
      typecheck + simulate green on the module and instantiations.
- [x] 2.2 Fill the two dpdmux edge rows in `core/connect.qnt`: uplink
      dpmac-only port-0-only, downlink dpni-only destroy-only; uplink
      teardown conservative destroy-only (design D3). Verify: existing
      frozen connection-surface traces replay unchanged; new edge
      actions simulate; no disconnect action exists for the downlink.
      [superseded: the uplink row is severed-witness, not destroy-only —
      clean disconnect per V-DPDMUX-3 rev 1, task 9.1 (dpdmux-typestate)]
- [x] 2.3 Amend `models/families/dpmac.qnt` (design D4): the mux-fed
      peer variant in the observation alphabet feeding the arbitration
      judgment; MAC inheritance scoped to the direct dpni↔dpmac edge.
      Verify: ladder green; the standing dpmac frozen traces replay
      unchanged.
- [x] 2.4 Mark and check the Apalache invariants (DPDMUX-I1 matrix,
      DPDMUX-I4 immutability, edge legality, the census judge), freeze
      the ITF traces for the new behaviors (including one mux-fed dpmac
      trace), and sync `models/COVERAGE.md` DPDMUX-I1…I8 dispositions —
      unknown 2 recorded deferred with the ioctl-portal trigger, the
      DPDK-CUSTOM face recorded typed-but-unwitnessed. Verify:
      marked-Apalache green within ladder bounds; ledger lint passes;
      no implicit row. [mux-fed dpmac trace freezes with task 8.1 after
      4.3 lands MuxFedPeer in Rust — the replay registry refuses an
      unlisted trace file]

## 3. Intent layer (vocabulary + derivation)

- [x] 3.1 Add the shared-uplink construct to the accepted vocabulary
      (ADR-0013 amendment) and the pure derivation with per-rule
      provenance: two knobs, VEB pinned, `custom_key_size` never sent,
      companion dpmcp in the demux's own container (design D5). Verify:
      unit tests per derivation rule; dry-run names each rule.
- [x] 3.2 Add the typed matrix refusal (an owner that cannot operate
      the method refuses at compile; the restool-only owner
      unrepresentable), the consumer-count bound at the `num_ifs` field
      envelope, and the downlink MAC rule scoped away from inherit.
      Refusal text in operator terms, no ADR/spec ids rendered. Verify:
      refusal unit tests including the over-envelope compile_tests
      case; the absent-downlink-MAC no-mutation test.
- [x] 3.3 Parse the construct in `dpaa2-config` (topology-config delta:
      linted enums, unknown steering owner refused at parse). Verify:
      round-trip parse test; unknown-owner refusal test.

## 4. Reconciler core (isomorphic Rust)

- [x] 4.1 Add `crates/dpaa2-api/src/families/dpdmux.rs` structurally
      isomorphic to the model: matrix law by construction, immutability
      drift refusal, census judgment, no runtime-operation surface.
      Verify: unit tests mirror the model laws; the wrong pairing does
      not compile or is constructor-refused.
- [x] 4.2 Add the plan surface on the lifted seam: companion → create →
      uplink wire → downlink wires, level-triggered and idempotent;
      destroy-only teardown classing for the downlink; edge-legality
      refusals ahead of the firmware; the engine's ensure pass consumes
      this typed plan — no shell-side re-statement of the recipe order
      (dpsw-review M1 class). Verify: plan unit tests including the
      illegal-connect refusal and the lying-exit-0 read-back case; a
      grep proves the engine is the plan's production consumer.
- [x] 4.3 Amend `families/dpmac.rs` isomorphic to 2.3: the mux-fed peer
      variant, the evb-uplink-netdev `CarrierSource` route, the scoped
      `MacRelation`. Verify: new unit tests for the mux-fed judgments;
      the standing dpmac test suite green unchanged.

## 5. Southbound shim (restool verbs)

- [x] 5.1 Drive create/destroy/info through the shim, rendering the
      compiled block verbatim with no `--custom-key-size` and
      create-time labeling. Verify: render unit tests field-for-field;
      ioctl-policy resolution covers the new verbs.
- [x] 5.2 Parse `dpdmux info` into the typed observation: version-gated
      fields as typed absence, per-bit raw escape for unknown option
      bits, the per-interface endpoint block; child-container destroy
      judged by read-back only; no probe path that can reach restool's
      SIGABRT decodes. Verify: parse unit tests over captured fixture
      output including missing-V3/V4-field and unknown-bit cases.

## 6. CLI surface

- [x] 6.1 Render the read-only demux detail row in
      `dpaa2ctl status --detail` and the honest mux-fed dpmac port face
      (peer named, no MAC relation rendered). Verify: snapshot tests
      including a version-gated-absence row and a mux-fed port.
- [x] 6.2 Render the dry-run preview of the shared-uplink pass from the
      typed plan (classes from the carried plan, the plan/render pair
      idiom — dpsw-review M4 class: no ensure pass without a preview).
      Verify: dry-run snapshot over an unconverged shared-uplink intent;
      a converged intent previews as no planned action.

## 7. Orchestration and capacity (#15 rows and pass, design D10)

- [x] 7.1 Flip the dpdmux dispatch row `Unimplemented → Execute` and add
      the family's guarded actions to the orchestration model; ORCH
      invariants and the mask-a-family retro-oracle stay green. Verify:
      orchestration ladder green; removing the row fails the build.
- [x] 7.2 Add the admission rows (1 dpmcp on kernel bind, zero on DPDK
      claim) with at least one non-fresh census fixture (the aged-board
      rule) and the dry-run render. Verify: admission unit tests
      including the pool-tight refusal naming the dpmcp row.

## 8. Verify harness (twins, suites, capture tap)

- [x] 8.1 Add MBT twins for the dpdmux typestates and edge laws plus
      the amended dpmac alphabet; freeze the new ITF traces, standing
      corpus replaying green first; explicit witness-demand assertions
      for both new edge kinds, the negative stated (dpsw-review M15
      class). Verify: `cargo test` replay green; every refusal face
      reached by at least one trace; the connection-surface test names
      both dpdmux kinds.
- [x] 8.2 Render the discovery suite inside the envelope with the
      capture tap: deferred controls 1–2 (control 2 cross-container — a
      child dpni against the demux, pre-proving the witness topology's
      connect, design D9), unknown 1 (the first create is the V4-pad
      experiment), the MC-global ledger delta; scratch child where
      containable. Verify: suite renders as a reviewable script with
      inline expectations; envelope check green; unknown 2 has no probe
      (design D8).
- [x] 8.3 Render the witness suite: structural shared-uplink
      convergence with dpmac.7 flagged uplink, kernel + VFIO-child
      downlinks, bind judged from `evb%d`/`evb%dp%d` netdevs never the
      probe exit, idempotence, typed teardown; capture tap on. Verify:
      render + envelope green; the bind judgment names netdevs in the
      script; every evb kernel-facing literal (netdev basenames, driver
      runtime name) pins to the board-facts record (bead 28o mechanism).

## 9. Board program (two sittings, design D9)

- [x] 9.1 Pass the pre-sitting gates (R1 offline pre-check: suite
      intents converged end to end against the fake backend, a typed
      refusal kills the sitting; board-facts pin green), land the
      pre-run record commit, then run the discovery sitting via the
      operator; bank the verdicts under their V-suite ids; set the uplink edge-row teardown policy from the
      disconnect verdict (upgrade to severed-witness only on a clean
      disconnect, amending the witness-demand scoping accordingly);
      record the global-ledger row or the banked zero; amend
      `docs/baseline/dpdmux.md` unknowns and the two deferred controls.
      Verify: PASS record committed; baseline register updated; the
      edge-row policy cites the verdict.
- [x] 9.2 Pass the same pre-sitting gates and pre-run record commit,
      then run the witness sitting end to end via the operator; bank
      the structural PASS.
      Verify: converged read-back, re-run plans nothing, teardown
      restores the pre-suite census, capture fixtures banked for #10.

## 10. Docs close-out

- [x] 10.1 Land the ADR amendments (ADR-0013 shared-uplink vocabulary,
      ADR-0022 rows with their settled policy, the ADR-0001 C2
      inheritance scoping — atemporal prose throughout), sync
      `docs/ROADMAP.md` row #12, CHANGELOG via cliff, and run the
      doc-bank sweep: any sealed task text naming an overturned design
      decision gets a one-line bracketed supersession note
      (annotate-at-bank rule). Verify: anchored-refs and ledger lints
      green; `scripts/checks/quality-floor.sh` passes.

## Workflow follow-up

- Run `/epic-review dpdmux-typestate` after the last task group lands.
- Archive the change with `/opsx:archive dpdmux-typestate` once the
  review's break-fixes are sealed.
