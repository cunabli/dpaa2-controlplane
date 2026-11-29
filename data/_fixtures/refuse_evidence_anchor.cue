// Refused: an anchor-addressed evidence row with an empty anchor.
// expect: evidence.anchor: invalid value "" (out of bound !="")
package fixtures

import "cunabli.dev/dpaa2/dpaa2"

pin: dpaa2.#Provenance & {
	kernel: {describe: "k", head: "f3ce2b8e0aec72f954cc88db8461cab6b3232e27", uapi_commit: "a2ad5533f862c7f7718edf8ff06c779b997fe651"}
	restool: {tag: "r", commit: "d9fbfc68018c8dbe33bdf236dc6b4c02f15aa6e1"}
}

evidence: dpaa2.#Evidence & {id: "fixture/capture@A0", file: "models/board/fixture.log", anchor: "", provenance: pin}
