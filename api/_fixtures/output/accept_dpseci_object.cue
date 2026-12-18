// Well-formed: a crypto interface a child container holds, read in full.
package fixtures

import "cunabli.dev/dpaa2/api/output"

document: output.#Document & {
	kind:           "dpseci"
	schema_version: 1
	family:         "dpseci"
	id:             "dpseci.0"
	container:      "dprc.2"
	label:          null
	plugged:        true
	num_tx_queues:  2
	num_rx_queues:  null
	tx_priorities: [1, 2]
	options: ["has_cg", "0x4"]
	api_version: {major: 5, minor: 3}
}
