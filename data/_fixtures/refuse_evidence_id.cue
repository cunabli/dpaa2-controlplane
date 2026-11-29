// Refused: an evidence id off the <suite>/<capture-stem>@L<line> scheme.
// expect: evidence.id: invalid value "fixture/capture@1" (out of bound =~"^[^/]+/[^/]+@[LFA][0-9]+$")
package fixtures

import "cunabli.dev/dpaa2/dpaa2"

pin: dpaa2.#Provenance & {
	kernel: {describe: "k", head: "f3ce2b8e0aec72f954cc88db8461cab6b3232e27", uapi_commit: "a2ad5533f862c7f7718edf8ff06c779b997fe651"}
	restool: {tag: "r", commit: "d9fbfc68018c8dbe33bdf236dc6b4c02f15aa6e1"}
}

evidence: dpaa2.#Evidence & {id: "fixture/capture@1", file: "models/board/fixture.log", line: 1, provenance: pin}
