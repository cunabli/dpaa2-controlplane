// Well-formed: an explain document the schema accepts; guards against a vacuous refusal.
package fixtures

import "cunabli.dev/dpaa2/api/output"

document: output.#Document & {
	kind:           "error_code"
	schema_version: 1
	code:           "E0002"
	name:           "host-io"
	summary:        "A read or a write on the host failed."
	explanation:    "The operating system refused a read.\n\nLook at the path."
}
