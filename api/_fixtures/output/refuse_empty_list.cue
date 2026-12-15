// Refused: an error document lists no reason.
// expect: document.errors: incompatible list lengths (0 and 1)
package fixtures

import "cunabli.dev/dpaa2/api/output"

document: output.#Document & {
	kind:           "error"
	schema_version: 1
	errors: []
}
