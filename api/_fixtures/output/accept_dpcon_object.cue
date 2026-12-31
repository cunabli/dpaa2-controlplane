// Well-formed: an unlabelled concentrator read with no configuration file; its priority count
// is unknown.
package fixtures

import "cunabli.dev/dpaa2/api/output"

document: output.#Document & {
	kind:           "dpcon"
	schema_version: 1
	family:         "dpcon"
	id:             "dpcon.4"
	container:      "dprc.1"
	label:          null
	plugged:        false
	custody:        null
	num_priorities: null
}
