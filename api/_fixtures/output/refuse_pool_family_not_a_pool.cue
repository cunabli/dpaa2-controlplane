// Refused: a buffer pool names a family that is not a pool family.
// expect: document.family:
package fixtures

import "cunabli.dev/dpaa2/api/output"

document: output.#DpbpObject & {
	kind:           "dpbp"
	schema_version: 1
	family:         "dpni"
	id:             "dpni.3"
	container:      "dprc.1"
	label:          null
	plugged:        true
	custody:        null
}
