// Well-formed: a communication interface with a peer and the link up.
package fixtures

import "cunabli.dev/dpaa2/api/output"

document: output.#Document & {
	kind:                "dpci"
	schema_version:      1
	family:              "dpci"
	id:                  "dpci.0"
	container:           "dprc.1"
	label:               null
	plugged:             false
	num_priorities:      2
	connection:          "connected"
	peer:                "dpci.1"
	peer_num_priorities: 2
	link:                "up"
}
