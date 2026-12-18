// Refused: a dpseci option is written in the library's variant spelling, not in lower snake case.
// expect: document.options.0:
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
	options: ["HasCg"]
	api_version: {major: 5, minor: 3}
}
