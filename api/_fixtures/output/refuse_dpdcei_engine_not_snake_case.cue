// Refused: the engine is not in lower snake case.
// expect: document.engine:
package fixtures

import "cunabli.dev/dpaa2/api/output"

document: output.#DpdceiObject & {
	kind:           "dpdcei"
	schema_version: 1
	family:         "dpdcei"
	id:             "dpdcei.0"
	container:      "dprc.1"
	label:          null
	plugged:        true
	engine:         "Compression"
}
