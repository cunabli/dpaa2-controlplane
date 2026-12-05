// Scenario module for board suite V-TIERC-S1-1 (tier-c-families task 6.1,
// tier-c-families design D5): the dpdbg leg of the S1 sitting's live
// differential. One driven step: create the dpdbg singleton in dprc.1, the
// only container firmware allows it in (DPDBG-I1).
//
// The trace is create-only, for two reasons:
//   (a) the livediff recreate probe's trace contract: the object must be
//       alive at walk end, so the probe's second create meets a live
//       singleton; the leg's teardown carries the destroy.
//   (b) an unattended livediff walk aborts on any later step whose refs
//       name the dpdbg: root residents force per-step confirmation (the
//       driver's root_resident rule), which nobody answers.
// V-DPDBG-1's vdpdbg1 trace keeps the plug, rescan, and destroy steps.
//
// Guards leave exactly one action enabled, so any seed freezes the same
// one-step trace:
//
//   pnpm exec quint run models/board/V-TIERC-S1-1/vtiercs1_dpdbg.qnt \
//     --main=vtiercs1_dpdbg --mbt --max-steps=1 --n-traces=1 \
//     --max-samples=1 --out-itf=models/board/V-TIERC-S1-1/vtiercs1_dpdbg.itf.json
//
// Named invariants: none — the machine's guards carry the model gate.
// TLA+ escalation: none.
module vtiercs1_dpdbg {
  import types.* from "../../core/types"
  import params.* from "../../families/params"

  pure val REF_DPMACS: Set[int] = Set(3, 4, 5, 6, 7, 8, 9, 10, 17)

  import machine(
    PARAMS = ALL_PARAMS,
    BOOT_DPMACS = REF_DPMACS
  ) as m from "../../core/machine"

  action init = m::init

  // The create, in the Linux root. The counter disables it afterwards, as
  // does the singleton gate in `canCreate`.
  action createObject = {
    nondet fam = Set(Dpdbg).oneOf()
    nondet c = Set(m::dprc1).oneOf()
    all {
      m::s.nextNum.get(Dpdbg) == 0,
      m::createObjectAt(fam, c),
    }
  }

  action step = any { createObject }

  // The scenario as one forward walk: the dpdbg singleton is created in the
  // Linux root and stays alive at walk end; the create is disabled after it.
  run vtiercs1_dpdbgWalkTest =
    init
      .then(createObject)
      .expect(m::s.objs.get({ fam: Dpdbg, num: 0 }).parent == Some(m::dprc1))
      .then(createObject.fail())
}
