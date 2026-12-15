// Refused: a document carries a schema_version its kind does not have.
// expect: document.schema_version: conflicting values 1 and 2
package fixtures

import "cunabli.dev/dpaa2/api/output"

document: output.#Document & {
	kind:           "readiness"
	schema_version: 2
	ready:          true
}
