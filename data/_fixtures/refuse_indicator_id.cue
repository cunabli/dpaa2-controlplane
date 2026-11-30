// Refused: an indicator whose id is not a kebab-case slug.
// expect: indicator.id: invalid value "Not_A_Slug"
package fixtures

import "cunabli.dev/dpaa2/dpaa2"

pin: dpaa2.#Provenance & {
	kernel: {describe: "k", head: "f3ce2b8e0aec72f954cc88db8461cab6b3232e27", uapi_commit: "a2ad5533f862c7f7718edf8ff06c779b997fe651"}
	restool: {tag: "r", commit: "d9fbfc68018c8dbe33bdf236dc6b4c02f15aa6e1"}
}

ev: dpaa2.#Evidence & {id: "fixture/capture@L1", file: "models/board/fixture.log", line: 1, provenance: pin}

indicator: dpaa2.#Indicator & {id: "Not_A_Slug", behavior: "b", evidence: [ev], revisit: "r", sightings: [{observed: ev, fw: "10.39.0"}]}
