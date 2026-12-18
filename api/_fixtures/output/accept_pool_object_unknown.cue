// Well-formed: an unlabelled concentrator read with no configuration file.
package fixtures

import "cunabli.dev/dpaa2/api/output"

document: output.#Document & {
	kind:           "pool_object"
	schema_version: 1
	family:         "dpcon"
	id:             "dpcon.4"
	container:      "dprc.1"
	label:          null
	plugged:        false
	custody:        null
}
