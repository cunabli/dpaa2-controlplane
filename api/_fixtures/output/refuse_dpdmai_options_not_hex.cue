// Refused: the options value is not written as 0x and its hex value.
// expect: document.options:
package fixtures

import "cunabli.dev/dpaa2/api/output"

document: output.#DpdmaiObject & {
	kind:           "dpdmai"
	schema_version: 1
	family:         "dpdmai"
	id:             "dpdmai.0"
	container:      "dprc.1"
	label:          null
	plugged:        true
	num_priorities: 2
	num_queues:     4
	options:        "1"
}
