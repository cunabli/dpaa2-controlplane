// Well-formed: a dpni the root holds, read in full.
package fixtures

import "cunabli.dev/dpaa2/api/output"

document: output.#Document & {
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
		options: ["single_sender", "custom_cg", "0x80000000"]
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
