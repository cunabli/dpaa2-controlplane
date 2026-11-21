# Tasks

## 1. Flip precondition (D1)

- [ ] 1.1 Land the consumed-surface precondition: enumerate each
      family's dispatch-routed composites from the routing itself, hold
      any transcription with a drift check, and extend the premature-flip
      refusal so a portal row for a family with an uncarried routed
      method fails at compile-test time; verify the check names the
      uncarried method and passes for dpmac (already complete) while
      refusing every other family today.

## 2. dpio slice — unblocks the calibration sitting

- [ ] 2.1 Open with the slice grilling (D4): classify `dpio_create` and
      `pool_destroy` legs single-family vs cross-family, settle the
      altitude, then carry them; verify the shared contract suite passes
      the portal unforked and the precondition turns green for dpio.
- [ ] 2.2 Implement the observe differential in the livediff instrument
      (mc-portal-backend D19, the held design): the family's carried
      observes plus the root-census instrument check through both
      backends under the tap; verify offline against the fake MC with a
      seeded divergence and a clean pass, and restore the V-FLIP-DPIO-1
      runbook's observe step.

## 3. Family slices in campaign order (D3)

- [ ] 3.1 dpmac: nothing to carry — verify the precondition proves the
      composite surface complete and record it as the slice's evidence.
- [ ] 3.2 dpni: carry `dpni_get_link_state`; verify contract suite and
      precondition green.
- [ ] 3.3 dpsw: carry its observe/create/destroy trio; verify as 3.2.
- [ ] 3.4 dpdmux: carry its trio; verify as 3.2.
- [ ] 3.5 dpseci: carry its trio; verify as 3.2.
- [ ] 3.6 dpcon, dpmcp, dpbp: carry the remaining pool creates and
      destroys; verify as 3.2.
- [ ] 3.7 dprc: carry the census walk (`observe_containers`,
      `observe_container`, `read_inventory`), the assign/connect/label
      surface, and settle `observe_pool`'s crediting; verify the
      full-portal contract suite passes and the precondition turns green
      for dprc.

## 4. Close-out

- [ ] 4.1 Verify the not-carried surface is empty: the campaign-scoped
      refusal class has no remaining producers once 3.7 lands, and the
      typed variant's retirement rides mc-portal-backend's final flip;
      document the carried surface as the DPL-generation foundation in
      the roadmap row this change settles.
