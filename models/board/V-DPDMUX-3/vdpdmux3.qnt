// Scenario module for board suite V-DPDMUX-3 (dpdmux-typestate task 8.2,
// bead dpaa2-controlplane-17y.20): the dpdmux discovery sitting of design
// D9 (dpdmux-typestate). It settles four board questions in one pass and
// re-runs nothing banked — V-DPDMUX-1 and V-DPDMUX-2 stand as cited.
//
// The trace stands the objects; the hook controls.sh asks the
// questions, because three of the four answers are either-way (a refusal
// is a disabled action, and the model forbids any dpdmux-edge disconnect
// outright: edgeOfDestroyOnly in core/machine.qnt). Four steps:
//
//   0. the demux, in the Linux root — the suite's FIRST dpdmux create IS
//      the V4-CREATE pad experiment (docs/baseline/dpdmux.md unknown 1):
//      restool v2.4 marshals the 10.40 layout under the V4 cmdid, so the
//      create's acceptance plus its presence and `dpdmux info` read-back
//      answer whether MC 10.39 reads those bytes as pad. Generated with
//      --pool-record, so `dprc show mc.global --resources` is read before
//      step 0 and after it: the MC-global ledger delta across one dpdmux
//      create (V-DPCON-2 pattern; zero is a bankable verdict too).
//   1. its uplink (interface 0) connected to dpmac.4 — the spare,
//      unwired dpmac V-DPDMUX-1 used, outside the ADR-0003 total-deny set
//      and the flagged wired pair; the legal face of connect.legalPorts.
//   2. a scratch child container under the root.
//   3. a dpni created in that child.
//
// The hook then runs deferred control 2 (downlink accept with the uplink
// populated, CROSS-CONTAINER: the child dpni onto interface 1, issued at
// the root ancestor, read back from both ends), then deferred control 1
// (the dpmac uplink disconnect, banked either way: its verdict sets the
// uplink row's teardown policy at the dpdmux-typestate task 9.1 sitting,
// design D3 of dpdmux-typestate). Control 2 runs first so the uplink is
// populated when the downlink is asked for.
//
// Not probed — design D8 (dpdmux-typestate) unknown 2, evb probe-reset vs
// stored skip flags: no owner on the restool transport can write the
// resetable mask, so there is nothing to observe surviving the reset; it
// ships as the typed conservative facet with the ioctl-portal trigger.
//
// The demux stays unplugged, so evb never probes it and no kernel bind is
// asked of anything (no standing topology is bound). There are no
// destroy steps and the hook destroys nothing; the suite's unconditional
// teardown trap destroys the dpni, the child, then the demux, newest
// first, whatever the hook's connects left standing.
//
// Guards leave exactly one action enabled per state, so any seed
// freezes the same four-step trace:
//
//   pnpm exec quint run models/board/V-DPDMUX-3/vdpdmux3.qnt --main=vdpdmux3 \
//     --mbt --max-steps=4 --n-traces=1 --max-samples=1 \
//     --out-itf=models/board/V-DPDMUX-3/vdpdmux3.itf.json
//
// Generated with the hook and the pool instrument:
//
//   cargo run -p dpaa2-verify -- generate --trace models/board/V-DPDMUX-3/vdpdmux3.itf.json \
//     --id V-DPDMUX-3 --out models/board/V-DPDMUX-3 \
//     --hook models/board/V-DPDMUX-3/controls.sh --pool-record
//
// Run with the ADR-0004 §8 capture tap through the one-step wrapper plan
// probes.json, from the checkout root (the generator emits no tap, so the
// whole script is one tapped step; its capture holds step 0's create
// bytes, the V4-pad evidence):
//
//   mkdir -p results/V-DPDMUX-3-rev1 && \
//     dpaa2-verify drive --probes models/board/V-DPDMUX-3/probes.json \
//     --transcript results/V-DPDMUX-3-rev1/probes.jsonl
//
// The transcript shares the script's results dir, so the capture files
// land beside the suite's own results; drive does not create that dir.
//
// Running V-DPDMUX-3.sh alone is the no-capture path.
//
// Named invariants: none — the machine's guards carry the model gate.
// TLA+ escalation: none.
module vdpdmux3 {
  import types.* from "../../core/types"
  import params.* from "../../families/params"

  pure val REF_DPMACS: Set[int] = Set(3, 4, 5, 6, 7, 8, 9, 10, 17)

  import machine(
    PARAMS = ALL_PARAMS,
    BOOT_DPMACS = REF_DPMACS
  ) as m from "../../core/machine"

  pure val theDpdmux: ObjId = { fam: Dpdmux, num: 0 }
  pure val theDpmac: ObjId = { fam: Dpmac, num: 4 }
  pure val scratchDprc: ObjId = { fam: Dprc, num: 2 }

  action init = m::init

  // 0. The demux first (the V4-pad create), 3. the dpni once the child
  //    stands. The per-family counters serialize the picks.
  action createObject = {
    nondet fam = Set(Dpdmux, Dpni).oneOf()
    nondet c = Set(m::dprc1, scratchDprc).oneOf()
    all {
      if (fam == Dpdmux) and {
        c == m::dprc1,
        m::s.nextNum.get(Dpdmux) == 0,
      } else and {
        c == scratchDprc,
        m::s.nextNum.get(Dprc) == 3,
        m::s.nextNum.get(Dpni) == 0,
      },
      m::createObjectAt(fam, c),
    }
  }

  // 1. Uplink to the spare dpmac, once the demux stands and before the
  //    child exists.
  action connectEdge = {
    nondet a = Set({ obj: theDpdmux, port: 0 }).oneOf()
    nondet b = Set({ obj: theDpmac, port: 0 }).oneOf()
    all {
      m::s.nextNum.get(Dpdmux) == 1,
      m::s.nextNum.get(Dprc) == 2,
      m::connectEdgeAt(a, b),
    }
  }

  // 2. The scratch child, once the uplink is populated.
  action createContainer = {
    nondet parent = Set(m::dprc1).oneOf()
    all {
      m::s.nextNum.get(Dprc) == 2,
      m::s.conns.size() > 0,
      m::createContainerAt(parent),
    }
  }

  action step = any { createObject, connectEdge, createContainer }

  // The scenario as one forward walk: the demux in the Linux root, its
  // uplink to dpmac.4, the scratch child, and a dpni in the child; the
  // demux stays unplugged and unbound.
  run vdpdmux3WalkTest =
    init
      .then(createObject)
      .expect(m::s.objs.get(theDpdmux).parent == Some(m::dprc1))
      .then(connectEdge)
      .expect(m::s.conns.size() == 1)
      .then(createContainer)
      .expect(m::s.dprcs.keys().contains(scratchDprc))
      .then(createObject)
      .expect(and {
        m::s.objs.get({ fam: Dpni, num: 0 }).parent == Some(scratchDprc),
        m::s.conns.size() == 1,
        not(m::s.objs.get(theDpdmux).plugged),
        m::s.objs.get(theDpdmux).bind == Unbound,
      })
}
