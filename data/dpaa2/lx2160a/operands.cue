// The tier-C create operands the verify harness drives, the same values the
// offline byte-differential pins
// (crates/dpaa2-verify/tests/lifecycle_families_differential.rs; tier-c-families design
// D8, D15). Edit by hand; the verify adapter reads the export.
package lx2160a

import "cunabli.dev/dpaa2/dpaa2"

create_operands: dpaa2.#CreateOperands & {
	dpci: num_of_priorities: 2
	dpdcei: {engine: "decompression", priority: 3}
	dpdmai: {priorities: [4, 5], num_queues: 2}
}

// DPAIOP-I1: LX2160 has no AIOP, and MC 10.18.0 or later refuses its create.
_dpaiop_i1: dpaa2.#Evidence & {
	id:         "baseline/dpaiop@A1"
	file:       "docs/baseline/dpaiop.md"
	anchor:     "| DPAIOP-I1 |"
	provenance: _pin
}

// DPRTC-I1: dprtc is a singleton, and a second create is refused with 0x8.
_dprtc_i1: dpaa2.#Evidence & {
	id:         "baseline/dprtc@A1"
	file:       "docs/baseline/dprtc.md"
	anchor:     "| DPRTC-I1 |"
	provenance: _pin
}

// The declared refusal probes the verify harness fires (tier-c-families design
// D3, D5; ruling R-7.1-1 on bead dpaa2-controlplane-lvt1.16), through one
// family-agnostic mechanism; another board's export may declare a different set.
refusal_probes: [ID=string]: dpaa2.#RefusalProbe & {id: ID}

// The V-DPAIOP-1 create: the root as AIOP container, AIOP id 0, as restool sends it.
refusal_probes: "dpaiop-create": {
	family: "dpaiop"
	verb:   "dpaiop.create"
	operands: {aiop_id: 0, aiop_container_id: 1}
	legs:     "both"
	restool: ["restool", "dpaiop", "create", "--aiop-container-id=dprc.1"]
	expected: "0x6"
	evidence: [_dpaiop_i1]
}

// restool has no bare open, so only the portal leg reaches the firmware. An
// open of a never-created object refuses 0x6 (V-TIERC-S2-1 rev1); the 0x8
// dead-open precedent is the open of a destroyed id.
refusal_probes: "dpaiop-open-absent": {
	family: "dpaiop"
	verb:   "dpaiop.open"
	operands: object_id: 0
	legs:     "portal-only"
	expected: "0x6"
	evidence: [_dpaiop_i1, _deadopen_capture, _enxio_open_absent]
}

// restool refuses the same destroy client-side (find_obj), so only the
// portal leg reaches the firmware, as with the dead open.
refusal_probes: "dpaiop-destroy-absent": {
	family: "dpaiop"
	verb:   "dpaiop.destroy"
	operands: object_id: 0
	legs:     "portal-only"
	expected: "0x8"
	evidence: [_dpaiop_i1, _deadopen_capture]
}

// Token 0 needs no object, so the outcome depends on whether the firmware
// links the dpaiop module: either outcome banks.
refusal_probes: "dpaiop-api-version-token0": {
	family: "dpaiop"
	verb:   "dpaiop.get_api_version"
	operands: {}
	legs:     "portal-only"
	expected: "unknown"
	evidence: [_dpaiop_i1]
}

// A second create while the DPL-born dprtc.0 stands (V-DPRTC-1 precedent).
refusal_probes: "dprtc-create-second": {
	family: "dprtc"
	verb:   "dprtc.create"
	operands: {}
	legs:     "both"
	restool: ["restool", "dprtc", "create", "--container=dprc.1"]
	expected: "0x8"
	evidence: [_dprtc_i1]
}
