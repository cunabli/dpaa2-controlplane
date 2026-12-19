// Refused: a counter marks whether the firmware lists it with a word, not a boolean.
// expect: document.counters.0.expected:
package fixtures

import "cunabli.dev/dpaa2/api/output"

document: output.#DpmacObject & {
	kind:           "dpmac"
	schema_version: 1
	family:         "dpmac"
	id:             "dpmac.7"
	label:          null
	link_type:      "phy"
	eth_if:         "usxgmii"
	max_rate:       10000
	mac:            "02:00:00:00:00:07"
	arbitration:    "kernel-owned"
	peer:           "dpni.3"
	mac_relation:   "inherited"
	carrier:        "up"
	counter_rows: {
		read:     1
		expected: 1
	}
	counters: [{
		counter:  "rx pause"
		value:    1
		expected: "yes"
	}]
}
