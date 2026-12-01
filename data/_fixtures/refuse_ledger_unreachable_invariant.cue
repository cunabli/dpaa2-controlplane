// Refused: an unreachable ledger row cites two captures and no baseline invariant.
// expect: ledger.rows."dpaiop.get_attributes"._invariants: invalid value []
package fixtures

import "cunabli.dev/dpaa2/dpaa2"

pin: dpaa2.#Provenance & {
	kernel: {describe: "k", head: "f3ce2b8e0aec72f954cc88db8461cab6b3232e27", uapi_commit: "a2ad5533f862c7f7718edf8ff06c779b997fe651"}
	restool: {tag: "r", commit: "d9fbfc68018c8dbe33bdf236dc6b4c02f15aa6e1"}
}

verbs: [ID=string]: dpaa2.#Verb & {id: ID}
verbs: "dpaiop.get_attributes": {base: 0x004, version: 1}
ledger: dpaa2.#Ledger & {"verbs": verbs, rows: "dpaiop.get_attributes": {
	backend: "unreachable"
	evidence: [
		{id: "fixture/capture-a@L1", file: "models/board/fixture-a.mc", line: 1, provenance: pin},
		{id: "fixture/capture-b@L1", file: "models/board/fixture-b.mc", line: 1, provenance: pin},
	]
}}
