// Well-formed: a communication interface whose peer and link restool did not print.
package fixtures

import "cunabli.dev/dpaa2/api/output"

document: output.#Document & {
	kind:                "dpci"
	schema_version:      1
	family:              "dpci"
	id:                  "dpci.3"
	container:           "dprc.2"
	label:               "ring0"
	plugged:             true
	num_priorities:      null
	connection:          null
	peer:                null
	peer_num_priorities: null
	link:                null
}
