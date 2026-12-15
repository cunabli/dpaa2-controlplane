// Refused: a readiness document omits the required ready field.
// expect: document.ready: incomplete value bool
package fixtures

import "cunabli.dev/dpaa2/api/output"

document: output.#Document & {
	kind:           "readiness"
	schema_version: 1
}
