// Well-formed: a port with no peer and no MAC relation, whose counter rows do not match the
// firmware's.
package fixtures

import "cunabli.dev/dpaa2/api/output"

document: output.#Document & {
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
	carrier:        "driverless"
	counter_rows: {
		read:     30
		expected: 28
	}
	counters: null
}
