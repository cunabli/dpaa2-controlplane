// Well-formed: a DMA interface whose attributes restool did not print.
package fixtures

import "cunabli.dev/dpaa2/api/output"

document: output.#Document & {
	kind:           "dpdmai"
	schema_version: 1
	family:         "dpdmai"
	id:             "dpdmai.1"
	container:      "dprc.2"
	label:          null
	plugged:        false
	num_priorities: null
	num_queues:     null
	options:        null
	priorities:     null
}
