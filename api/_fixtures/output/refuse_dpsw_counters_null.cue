// Refused: an interface's counters are a list even when it has none, never null.
// expect: document.interfaces.0.counters:
package fixtures

import "cunabli.dev/dpaa2/api/output"

document: output.#DpswObject & {
	kind:              "dpsw"
	schema_version:    1
	family:            "dpsw"
	id:                "dpsw.7"
	container:         "dprc.1"
	label:             null
	plugged:           true
	driver:            null
	num_ifs:           null
	max_vlans:         null
	max_fdbs:          null
	max_fdb_entries:   null
	fdb_aging_time:    null
	max_fdb_mc_groups: null
	component_type:    null
	flooding_cfg:      null
	broadcast_cfg:     null
	mem_size:          null
	options:           null
	interfaces: [{
		interface:        "dpsw.7.0"
		connection:       null
		endpoint:         null
		link:             null
		taildrop:         null
		max_frame_length: null
		counters: null
	}]
}
