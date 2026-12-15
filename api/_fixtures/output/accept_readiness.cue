// Well-formed: a readiness document the schema accepts; guards against a vacuous refusal.
package fixtures

import "cunabli.dev/dpaa2/api/output"

document: output.#Document & {
	kind:           "readiness"
	schema_version: 1
	ready:          false
}
