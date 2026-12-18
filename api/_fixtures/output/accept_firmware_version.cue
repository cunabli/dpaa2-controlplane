// Well-formed: a firmware version document the schema accepts; guards against a vacuous refusal.
package fixtures

import "cunabli.dev/dpaa2/api/output"

document: output.#Document & {
	kind:           "firmware_version"
	schema_version: 1
	firmware: {major: 10, minor: 39, revision: 0}
	built_for: {major: 10, minor: 39, revision: 0}
}
