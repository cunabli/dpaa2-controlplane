// Well-formed: a live switch, a connected interface with a known and an unread counter.
package fixtures

import "cunabli.dev/dpaa2/api/output"

document: output.#Document & {
	kind:              "dpsw"
	schema_version:    1
	family:            "dpsw"
	id:                "dpsw.3"
	container:         "dprc.1"
	label:             null
	plugged:           true
	driver:            null
	num_ifs:           2
	max_vlans:         16
	max_fdbs:          8
	max_fdb_entries:   1024
	fdb_aging_time:    300
	max_fdb_mc_groups: 32
	component_type:    "c_vlan"
	flooding_cfg:      "per_fdb"
	broadcast_cfg:     "per_fdb"
	mem_size:          4096
	options: ["ctrl_if_dis", "0x200"]
	interfaces: [{
		interface: "dpsw.3.0"
		connection: "connected"
		endpoint:  "dpni.11"
		link:      "up"
		taildrop: {enabled: true, threshold: 100, units: "buffers"}
		max_frame_length: 1522
		counters: [{counter: "tx_frames", value: 42}, {counter: "rx_frames", value: null}]
	}, {
		interface:        "dpsw.3.1"
		connection:       "disconnected"
		endpoint:         null
		link:             "n/a"
		taildrop:         null
		max_frame_length: 1522
		counters: []
	}]
}
