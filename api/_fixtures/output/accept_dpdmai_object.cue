// Well-formed: a DMA interface read in full.
package fixtures

import "cunabli.dev/dpaa2/api/output"

document: output.#Document & {
	kind:           "dpdmai"
	schema_version: 1
	family:         "dpdmai"
	id:             "dpdmai.0"
	container:      "dprc.1"
	label:          "dma0"
	plugged:        true
	num_priorities: 2
	num_queues:     4
	options:        "0x1"
	priorities:     null
}
