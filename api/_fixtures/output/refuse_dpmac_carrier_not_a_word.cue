// Refused: a driverless carrier is written in the library's variant spelling.
// expect: document.carrier:
package fixtures

import "cunabli.dev/dpaa2/api/output"

document: output.#DpmacObject & {
	kind:           "dpmac"
	schema_version: 1
	family:         "dpmac"
	id:             "dpmac.9"
	label:          null
	link_type:      "fixed"
	eth_if:         "other_serdes_protocol"
	max_rate:       1000
	mac:            "02:00:00:00:00:09"
	arbitration:    "offered"
	peer:           null
	mac_relation:   "pending"
	carrier:        "NoObservable"
	counter_rows: {
		read:     0
		expected: 0
	}
	counters: []
}
