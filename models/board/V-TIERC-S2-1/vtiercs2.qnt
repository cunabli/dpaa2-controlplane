// Scenario module for board suite V-TIERC-S2-1 (tier-c-families task 7.1,
// tier-c-families design D5): the S2 sitting's two model-born traces.
//
// (a) vtiercs2_probes.itf.json is init-only. The livediff passes that fire
//     the declared dpaiop and dprtc refusal probes walk it: each leg drives
//     nothing, so the observe differential witnesses that the census and the
//     family's pool rows are unchanged around the probes (ruling F5 on bead
//     dpaa2-controlplane-lvt1.16):
//
//   pnpm exec quint run models/board/V-TIERC-S2-1/vtiercs2.qnt \
//     --main=vtiercs2 --mbt --max-steps=0 --n-traces=1 \
//     --max-samples=1 --out-itf=models/board/V-TIERC-S2-1/vtiercs2_probes.itf.json
//
// (b) vtiercs2_dprtc_destroy.itf.json is one step: destroy the DPL-born
//     dprtc.0 in dprc.1. `drive` walks it with dprtc routed to the portal,
//     after the suite unbinds the kernel PTP driver; the model holds boot
//     objects unbound, so the destroy guard admits it (V-DPRTC-3 precedent):
//
//   pnpm exec quint run models/board/V-TIERC-S2-1/vtiercs2.qnt \
//     --main=vtiercs2 --mbt --max-steps=1 --n-traces=1 \
//     --max-samples=1 --out-itf=models/board/V-TIERC-S2-1/vtiercs2_dprtc_destroy.itf.json
//
// Guards leave exactly one action enabled, so any seed freezes the same
// trace.
//
// Named invariants: none — the machine's guards carry the model gate.
// TLA+ escalation: none.
module vtiercs2 {
  import types.* from "../../core/types"
  import params.* from "../../families/params"

  pure val REF_DPMACS: Set[int] = Set(3, 4, 5, 6, 7, 8, 9, 10, 17)

  import machine(
    PARAMS = ALL_PARAMS,
    BOOT_DPMACS = REF_DPMACS
  ) as m from "../../core/machine"

  action init = m::init

  // The destroy of the DPL-born singleton; afterwards it is gone, so
  // nothing stays enabled.
  action destroy = {
    nondet o = Set(m::dprtc0).oneOf()
    m::destroyAt(o)
  }

  action step = any { destroy }

  // Both traces as one forward walk from the shared init: the probes trace
  // is init alone, with dprtc.0 present and unbound; the destroy trace adds
  // the one destroy, after which nothing stays enabled.
  run vtiercs2WalkTest =
    init
      .expect(m::s.objs.get(m::dprtc0).bind == Unbound)
      .then(destroy)
      .expect(not(m::s.objs.keys().contains(m::dprtc0)))
      .then(destroy.fail())
}
