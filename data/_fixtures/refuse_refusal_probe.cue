// Refused: a portal-only refusal probe declaring a restool argv.
// expect: probe.restool: field not allowed
package fixtures

import "cunabli.dev/dpaa2/dpaa2"

probe: dpaa2.#RefusalProbe & {
	id:     "dpaiop-open-absent"
	family: "dpaiop"
	verb:   "dpaiop.open"
	operands: object_id: 0
	legs:     "portal-only"
	restool: ["restool", "dpaiop", "open"]
	expected: "0x8"
	evidence: [{id: "fixture/capture@A0", file: "models/board/fixture.log", anchor: "x", provenance: {
		kernel: {describe: "k", head: "f3ce2b8e0aec72f954cc88db8461cab6b3232e27", uapi_commit: "a2ad5533f862c7f7718edf8ff06c779b997fe651"}
		restool: {tag: "r", commit: "d9fbfc68018c8dbe33bdf236dc6b4c02f15aa6e1"}
	}}]
}
