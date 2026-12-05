// Scenario module for board suite V-LIFE-DPDMAI-1 (task 5.2; design D7 (ADR-0005)
// step 2's "per-family lifecycle scenarios"): the §5 canonical forward
// order for a dpdmai — its census companion (1 dpmcp, dpdmai.qnt draw)
// created and plugged in the Linux root, bus rescan, then the kernel's
// probe (fsl-dpaa2-qdma), attempted; the suite judges through the sysfs
// driver link that the dpdmai stays unbound (ADR-0008): the reference
// kernel registers no qdma driver. The create is bare — the V-DPDMAI-1
// inventory row's default question (num_queues on the wire, DPDMAI-I3/I5)
// — so the unbound read-back is the conforming answer and says nothing
// about the MC defaults themselves.
//
// The objects live in dprc.1 by necessity, not preference: kernel binds
// happen in the Linux root only (DPRC-I6). The judged trace ends at the
// probe attempt; the suite's unconditional teardown trap restores the root
// container.
//
// Guards leave exactly one action enabled per state, so any seed
// freezes the same six-step trace:
//
//   pnpm exec quint run models/board/V-LIFE-DPDMAI-1/vlife_dpdmai1.qnt --main=vlife_dpdmai1 \
//     --mbt --max-steps=6 --n-traces=1 --max-samples=1 \
//     --out-itf=models/board/V-LIFE-DPDMAI-1/vlife_dpdmai1.itf.json
//
// Named invariants: none — the machine's guards carry the model gate.
// TLA+ escalation: none.
module vlife_dpdmai1 {
  import types.* from "../../core/types"
  import params.* from "../../families/params"

  pure val REF_DPMACS: Set[int] = Set(3, 4, 5, 6, 7, 8, 9, 10, 17)

  import machine(
    PARAMS = ALL_PARAMS,
    BOOT_DPMACS = REF_DPMACS
  ) as m from "../../core/machine"

  pure val theDpmcp: ObjId = { fam: Dpmcp, num: 0 }
  pure val theDpdmai: ObjId = { fam: Dpdmai, num: 0 }

  action init = m::init

  // 1–2. Companion first, consumer last (§5 order), serialized by the
  //      per-family counters.
  action createObject = {
    nondet fam = Set(Dpmcp, Dpdmai).oneOf()
    nondet c = Set(m::dprc1).oneOf()
    all {
      if (fam == Dpmcp) m::s.nextNum.get(Dpmcp) == 0
      else and {
        m::s.nextNum.get(Dpmcp) == 1,
        m::s.nextNum.get(Dpdmai) == 0,
      },
      m::createObjectAt(fam, c),
    }
  }

  // 3–4. Plug in the same order, only once both exist.
  action plug = {
    nondet o = Set(theDpmcp, theDpdmai).oneOf()
    all {
      m::s.nextNum.get(Dpdmai) == 1,
      if (o == theDpmcp) true else m::s.objs.get(theDpmcp).plugged,
      m::plugAt(o),
    }
  }

  // 5. Root bus rescan makes both visible; disabled once the dpdmai is,
  //    so the run cannot rescan twice.
  action rescan = {
    nondet c = Set(m::dprc1).oneOf()
    all {
      m::s.objs.keys().contains(theDpdmai),
      m::s.objs.get(theDpdmai).plugged,
      not(m::s.objs.get(theDpdmai).busVisible),
      m::rescanAt(c),
    }
  }

  // 6. The kernel's probe, attempted: no bind and no draw (ADR-0008),
  //    because no driver claims a dpdmai on this kernel.
  action kernelBind = {
    nondet o = Set(theDpdmai).oneOf()
    nondet mcp = Set(theDpmcp).oneOf()
    m::kernelBindAt(o, Set(mcp), Set(), Set())
  }

  action step = any { createObject, plug, rescan, kernelBind }

  // The scenario as one forward walk: the dpmcp companion, then the dpdmai,
  // both plugged in the Linux root and rescanned visible; the kernel probe
  // is attempted and leaves no bind and no draw (ADR-0008), and the rescan
  // cannot fire twice.
  run vlife_dpdmai1WalkTest =
    init
      .then(createObject)
      .then(createObject)
      .then(plug)
      .then(plug)
      .expect(m::s.objs.get(theDpdmai).plugged)
      .then(rescan)
      .expect(m::s.objs.get(theDpdmai).busVisible)
      .then(kernelBind)
      .expect(and {
        m::s.objs.get(theDpdmai).bind == Unbound,
        m::s.objs.get(theDpmcp).allocatedBy == None,
      })
      .then(rescan.fail())
}
