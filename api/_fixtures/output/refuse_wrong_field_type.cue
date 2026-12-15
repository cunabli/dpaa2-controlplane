// Refused: a field holds a value of the wrong type.
// expect: document.ready: conflicting values "yes" and bool
package fixtures

import "cunabli.dev/dpaa2/api/output"

document: output.#Document & {
	kind:           "readiness"
	schema_version: 1
	ready:          "yes"
}
