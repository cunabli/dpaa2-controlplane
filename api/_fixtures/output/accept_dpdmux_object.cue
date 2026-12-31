// Well-formed: a demux that reads every value, its uplink on a dpmac with a known and an
// unread counter.
package fixtures

import "cunabli.dev/dpaa2/api/output"

document: output.#Document & {
	kind:             "dpdmux"
	schema_version:   1
	family:           "dpdmux"
	id:               "dpdmux.2"
	container:        "dprc.1"
	label:            null
	plugged:          false
	driver:           null
	method:           "custom"
	manip:            "dpdmux_manip_none"
	num_ifs:          1
	default_if:       0
	mem_size:         1024
	max_dmat_entries: 64
	max_mc_groups:    32
	max_vlan_ids:     16
	custom_key_size:  24
	options: ["bridge_en", "0x10"]
	interfaces: [{
		interface:        "dpdmux.2.0"
		connection:       "connected"
		endpoint:         "dpmac.4"
		link:             "up"
		max_frame_length: 1536
		counters: [
			{counter: "ingress_all_frames", value: 7},
			{counter: "ingress_discarded_frames", value: null},
		]
	}]
}
