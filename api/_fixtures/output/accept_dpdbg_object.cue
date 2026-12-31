// Well-formed: a debug object as its container lists it.
package fixtures

import "cunabli.dev/dpaa2/api/output"

document: output.#Document & {
	kind:           "dpdbg"
	schema_version: 1
	family:         "dpdbg"
	id:             "dpdbg.0"
	container:      "dprc.1"
	label:          "debug0"
	plugged:        true
}
