// Well-formed: a buffer pool a child container holds, under a name the intent declares.
package fixtures

import "cunabli.dev/dpaa2/api/output"

document: output.#Document & {
	kind:           "pool_object"
	schema_version: 1
	family:         "dpbp"
	id:             "dpbp.3"
	container:      "dprc.2"
	label:          "neta"
	plugged:        true
	custody:        "managed"
}
