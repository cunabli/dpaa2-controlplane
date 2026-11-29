# Tasks

## 1. Foundations (D5, D6)

- [x] 1.1 Complete the catalogue over the dispatch-consumed surface
      (bead ogz): the nine missing consumed verbs gain IR rows, the
      ledger re-derives, and the both-ways coverage check lands; verify
      the check names a deliberately removed row and the exported ledger
      counts grow accordingly.
- [x] 1.2 Land the `set_locked` encode arm (bead ykb) with its fixture
      and sweep-pin updates; verify the whitelist sweep and ledger
      checks stay green.
- [x] 1.3 Land the backend routing model (D6): the Quint routing law over
      ledger state × composite → per-leg backend, invariants replayed
      against the dispatch implementation per rule 6; verify the
      no-refused-leg and single-family-never-splits invariants hold and
      the replay re-derives the implementation's routing.
- [x] 1.4 Land the consumed-surface precondition (D1) over the completed
      catalogue: enumerate each family's dispatch-routed composites from
      the routing itself, hold any transcription with a drift check, and
      extend the premature-flip refusal so a portal row for a family
      with an uncarried routed method fails at compile-test time; verify
      the check names the uncarried method and passes for dpmac (already
      complete) while refusing every other family today.

## 2. dpio slice — unblocks the calibration sitting

- [x] 2.1 Open with the slice grilling (D4): classify `dpio_create` and
      `pool_destroy` legs single-family vs cross-family, settle the
      altitude, then carry them; verify the shared contract suite passes
      the portal unforked and the precondition turns green for dpio.
- [x] 2.2 Implement the observe differential in the livediff instrument
      (mc-portal-backend D19, the held design): the family's carried
      observes plus the root-census instrument check through both
      backends under the tap; verify offline against the fake MC with a
      seeded divergence and a clean pass, and restore the V-FLIP-DPIO-1
      runbook's observe step.

## 3. Family slices in campaign order (D3)

- [x] 3.1 dpmac: nothing to carry — verify the precondition proves the
      composite surface complete and record it as the slice's evidence.
- [x] 3.2 dpni: carry `dpni_get_link_state` and `create_dpni_in` (the 1.4
      carried-surface probe found the latter uncarried — the re-derived
      surface, not the hand inventory, is the scope); verify contract
      suite and precondition green.
- [x] 3.3 dpsw: carry its observe/create/destroy trio; verify as 3.2.
      (observe and create sealed; the destroy waits on the shared
      open-a-destroyed-object board probe — bead teb.9, blocker lah.27)
- [x] 3.4 dpdmux: carry its trio; verify as 3.2.
      (create and the composed observe sealed — the first dispatch-built
      read; destroy waits on the shared probe — bead teb.10)
- [x] 3.5 dpseci: carry its trio; verify as 3.2.
      (observe and create sealed, destroy row settled single-family;
      destroy waits on the shared probe — bead teb.11)
- [x] 3.6 dpcon, dpmcp, dpbp: carry the remaining pool creates; verify
      as 3.2. (the pool destroys were already carried generically by
      the 2.1 ruling — bead teb.12 records the scope cut and the slice
      rulings)
- [x] 3.7 dprc: carry the census walk (`observe_containers`,
      `observe_container`, `read_inventory`), the assign/connect/label
      surface, and settle `observe_pool`'s crediting; verify the
      full-portal contract suite passes and the precondition turns green
      for dprc.

## 4. Close-out

- [x] 4.1 Verify the not-carried surface is empty: the campaign-scoped
      refusal class has no remaining producers once 3.7 lands, and the
      typed variant's retirement rides mc-portal-backend's final flip;
      document the carried surface as the DPL-generation foundation in
      the roadmap row this change settles.
      Verified 2026-11-29: every remaining producer sits in the four ruled
      classes (bare `PortalMc` pending t4s, restool-routed fixed-path
      rescan R-3.7-2, tier-C families until #13, D16 operand overrides);
      the typed variant's retirement now rides beads t4s/#13 (the
      mc-portal-backend D13 amendment), not this change.
