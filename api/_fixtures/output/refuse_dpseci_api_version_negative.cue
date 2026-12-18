// Refused: an API version part is below zero.
// expect: document.api_version.major:
package fixtures

import "cunabli.dev/dpaa2/api/output"

document: output.#DpseciObject & {
	kind:           "dpseci"
	schema_version: 1
	family:         "dpseci"
	id:             "dpseci.0"
	container:      "dprc.2"
	label:          "crypto0"
	plugged:        true
	num_tx_queues:  2
	num_rx_queues:  2
	tx_priorities: [1, 2]
	options: ["has_cg"]
	api_version: {major: -1, minor: 3}
}
