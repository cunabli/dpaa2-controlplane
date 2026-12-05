// Scenario module for the V-FLIP-DPMAC-1 flip sitting (bead
// dpaa2-controlplane-lah.26.5): the destroy-recreate witness of boot
// dpmac.5, the probe's object (V-FLIP-DPMAC-1 probe rev1). The dpmac is
// destroyed in the Linux root, recreated in-DPC under its own mac id,
// plugged, and the root rescanned, so the trace ends at the boot
// baseline: the suite restores itself.
//
// The trace carries no unplug (the probe destroyed a plugged dpmac) and
// no bind or unbind steps: the harness driver owns the binding bracket
// around the destroy as typed choreography (ruling (a), bead
// dpaa2-controlplane-lah.26.5).
//
// Guards leave exactly one action enabled per state, so any seed
// freezes the same four-step trace:
//
//   pnpm exec quint run models/board/V-FLIP-DPMAC-1/vlife_dpmac1.qnt --main=vlife_dpmac1 \
//     --mbt --max-steps=4 --n-traces=1 --max-samples=1 \
//     --out-itf=models/board/V-FLIP-DPMAC-1/vlife_dpmac1.itf.json
//
// Named invariants: none — the machine's guards carry the model gate.
// TLA+ escalation: none.
module vlife_dpmac1 {
  import types.* from "../../core/types"
  import params.* from "../../families/params"

  pure val REF_DPMACS: Set[int] = Set(3, 4, 5, 6, 7, 8, 9, 10, 17)

  import machine(
    PARAMS = ALL_PARAMS,
    BOOT_DPMACS = REF_DPMACS
  ) as m from "../../core/machine"

  pure val theMac: int = 5
  pure val theDpmac: ObjId = { fam: Dpmac, num: theMac }

  action init = m::init

  // 1. Destroy the boot dpmac, only while it is the boot object
  //    (plugged and bus-visible), so the run cannot destroy twice.
  action destroy = {
    nondet o = Set(theDpmac).oneOf()
    all {
      m::s.objs.keys().contains(theDpmac),
      m::s.objs.get(theDpmac).busVisible,
      m::destroyAt(o),
    }
  }

  // 2. Recreate it in-DPC under the same mac id; it lands unplugged. The
  //    adapter reads this action by its own name (ruling R-7.2-2).
  action recreateBootDpmac = {
    nondet n = Set(theMac).oneOf()
    m::recreateBootDpmacAt(n)
  }

  // 3. Plug it back.
  action plug = {
    nondet o = Set(theDpmac).oneOf()
    m::plugAt(o)
  }

  // 4. Root bus rescan makes it visible again; disabled once it is.
  action rescan = {
    nondet c = Set(m::dprc1).oneOf()
    all {
      m::s.objs.keys().contains(theDpmac),
      m::s.objs.get(theDpmac).plugged,
      not(m::s.objs.get(theDpmac).busVisible),
      m::rescanAt(c),
    }
  }

  action step = any { destroy, recreateBootDpmac, plug, rescan }

  // The scenario as one forward walk: destroy the boot dpmac, recreate it
  // unplugged, plug it, and rescan it back to visible in the Linux root;
  // the rescan is disabled after that.
  run vlife_dpmac1WalkTest =
    init
      .then(destroy)
      .expect(not(m::s.objs.keys().contains(theDpmac)))
      .then(recreateBootDpmac)
      .expect(not(m::s.objs.get(theDpmac).plugged))
      .then(plug)
      .then(rescan)
      .expect(and {
        m::s.objs.get(theDpmac).parent == Some(m::dprc1),
        m::s.objs.get(theDpmac).plugged,
        m::s.objs.get(theDpmac).busVisible,
      })
      .then(rescan.fail())
}
