// Refused: a demux interface carries no taildrop; that block is a switch interface's.
// expect: document.interfaces.0.taildrop:
package fixtures

import "cunabli.dev/dpaa2/api/output"

document: output.#DpdmuxObject & {
	kind:             "dpdmux"
	schema_version:   1
	family:           "dpdmux"
	id:               "dpdmux.0"
	container:        "dprc.1"
	label:            null
	plugged:          false
	driver:           null
	method:           null
	manip:            null
	num_ifs:          null
	default_if:       null
	mem_size:         null
	max_dmat_entries: null
	max_mc_groups:    null
	max_vlan_ids:     null
	custom_key_size:  null
	options:          null
	interfaces: [{
		interface:        "dpdmux.0.0"
		connection:       null
		endpoint:         null
		link:             null
		max_frame_length: null
		taildrop:         null
		counters: []
	}]
}
