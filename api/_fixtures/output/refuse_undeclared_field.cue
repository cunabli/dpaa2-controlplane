// Refused: a document carries a field its kind does not define.
// expect: document.uptime: field not allowed
package fixtures

import "cunabli.dev/dpaa2/api/output"

document: output.#Document & {
	kind:           "readiness"
	schema_version: 1
	ready:          true
	uptime:         3
}
