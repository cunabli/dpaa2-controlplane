// Refused: a carrier the board could not read is a failure, never a null carrier.
// expect: document.carrier:
package fixtures

import "cunabli.dev/dpaa2/api/output"

document: output.#DpmacObject & {
	kind:           "dpmac"
	schema_version: 1
	family:         "dpmac"
	id:             "dpmac.9"
	label:          "wan0"
	link_type:      "fixed"
	eth_if:         "other_serdes_protocol"
	max_rate:       1000
	mac:            "02:00:00:00:00:09"
	arbitration:    "offered"
	peer:           null
	mac_relation:   null
	carrier:        null
	counter_rows: {
		read:     30
		expected: 28
	}
	counters: null
}
