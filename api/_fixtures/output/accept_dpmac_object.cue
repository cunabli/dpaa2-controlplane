// Well-formed: a kernel port read in full, its counters under the board's own names.
package fixtures

import "cunabli.dev/dpaa2/api/output"

document: output.#Document & {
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
		read:     2
		expected: 2
	}
	counters: [{
		counter: "rx all frames"
		value:   120
	}, {
		counter: "rx pause"
		value:   9191
	}]
}
