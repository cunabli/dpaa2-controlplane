// Well-formed: an I/O portal a child container holds, under a name the intent declares; its
// create attributes are unknown.
package fixtures

import "cunabli.dev/dpaa2/api/output"

document: output.#Document & {
	kind:           "dpio"
	schema_version: 1
	family:         "dpio"
	id:             "dpio.3"
	container:      "dprc.2"
	label:          "neta"
	plugged:        true
	custody:        "managed"
	num_priorities: null
	channel_mode:   null
}
