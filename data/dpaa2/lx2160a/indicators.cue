// Authored catalog of known firmware and restool behavior. Edit by hand: a
// row is minted only from a triaged observation (ADR-0028).
package lx2160a

import "cunabli.dev/dpaa2/dpaa2"

indicators: [ID=string]: dpaa2.#Indicator & {id: ID}

// The first OPEN command frame of a `dprc list` capture, inside the bracket.
_bracket_open: dpaa2.#Evidence & {
	id:         "V-DPSW-2/capture-dprc-list@L3"
	file:       "models/board/V-DPSW-2/capture-dprc-list.mc"
	line:       3
	provenance: _pin
}

// The label-tail command frame: `SUDO_GID=` after the label's NUL.
_label_tail: _evidence["V-DPSW-2/capture-01-create---label-scratch-child-dprc-as-vdpsw2@L212"]

indicators: "restool-bracketing-chatter": {
	behavior: "restool brackets every composite invocation with a closed chatter set (OPEN, CLOSE, per-family GET_API_VERSION, firmware GET_VERSION) that no consumed field depends on; the byte-differential classifies it Chatter, never Diverged."
	evidence: [
		_bracket_open,
		dpaa2.#Evidence & {
			id:         "findings/mc-response-surface@A1"
			file:       "docs/findings/mc-response-surface.md"
			anchor:     "Verbs restool issues inside these composites that no consumed field depends on, so they"
			provenance: _pin
		},
	]
	revisit: "A restool or MC release whose composites stop emitting the closed bracket set, or a family's restool backend retiring: re-triage the row."
	sightings: [{observed: _bracket_open, fw: "10.39.0"}]
}

indicators: "restool-label-tail": {
	behavior: "restool copies whole uninitialized buffers, so bytes past the first NUL in label and type string fields are capture artifact (environment text such as SUDO_GID=); the MC normalizes them, no read-back carries the tail, and the differ zeroes the fields before compare (the lah.21 mask rule)."
	evidence: [
		_label_tail,
		dpaa2.#Evidence & {
			id:         "findings/mc-response-surface@A2"
			file:       "docs/findings/mc-response-surface.md"
			anchor:     "restool sends uninitialised bytes after the NUL in label and type fields"
			provenance: _pin
		},
	]
	revisit: "A restool release that zero-initializes command buffers (the corpus stops showing tails), or the MC stops normalizing: re-triage the row."
	sightings: [{observed: _label_tail, fw: "10.39.0"}]
}

indicators: "dprc-get-res-ids-harness-only": {
	behavior: "restool emits dprc.get_res_ids (0x15c) only from `dprc list` while walking child containers; no converge path depends on it, and its corpus coverage is owed until a sitting with child containers standing banks a 0x15c frame."
	evidence: _dprc_res_ids_owed
	revisit:  "The retirement capture lands (V-FLIP-DPRC-1-getresids.sh banked with child containers present, bead dpaa2-controlplane-djr): the row narrows or retires with the UNCOVERED const."
	sightings: [{observed: _dprc_res_ids_owed[0], fw: "10.39.0"}]
}
