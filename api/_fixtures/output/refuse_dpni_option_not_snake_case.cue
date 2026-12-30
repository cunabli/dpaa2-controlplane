// Refused: a dpni option is written in the library's variant spelling, not in lower snake case.
// expect: document.attributes.options.0: invalid value "SingleSender"
package fixtures

import "cunabli.dev/dpaa2/api/output"

document: output.#DpniObject & {
	kind:           "dpni"
	schema_version: 1
	family:         "dpni"
	id:             "dpni.3"
	container:      "dprc.1"
	label:          "wan0"
	plugged:        true
	mac:            "02:00:00:00:00:03"
	connection:     "connected"
	peer:           "dpmac.7"
	link:           "down"
	driver:         "fsl_dpaa2_eth"
	interface:      "eth3"
	attributes: {
		options: ["SingleSender"]
		num_queues:          8
		num_tcs:             1
		mac_filter_entries:  16
		vlan_filter_entries: 0
		qos_entries:         0
		fs_entries:          64
		num_cgs:             1
		num_ceetm_ch:        1
		num_opr:             0
	}
}
