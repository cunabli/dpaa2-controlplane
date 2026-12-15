// Refused: a document names a kind the schema does not know.
// expect: document.kind: conflicting values "readiness" and "readyness"
package fixtures

import "cunabli.dev/dpaa2/api/output"

document: output.#Document & {
	kind:           "readyness"
	schema_version: 1
	ready:          true
}
