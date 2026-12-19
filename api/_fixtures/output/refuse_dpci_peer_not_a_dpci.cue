// Refused: the peer of a communication interface is not a dpci.
// expect: document.peer:
package fixtures

import "cunabli.dev/dpaa2/api/output"

document: output.#DpciObject & {
	kind:                "dpci"
	schema_version:      1
	family:              "dpci"
	id:                  "dpci.0"
	container:           "dprc.1"
	label:               null
	plugged:             false
	num_priorities:      2
	connection:          "connected"
	peer:                "dpni.1"
	peer_num_priorities: 2
	link:                "up"
}
