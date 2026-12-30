// Well-formed: a run that failed while acting lists what it undid and what remains.
package fixtures

import "cunabli.dev/dpaa2/api/output"

document: output.#Document & {
	kind:           "error"
	schema_version: 1
	errors: [{
		code:            "E0501"
		name:            "run-rolled-back"
		detail:          "MC command refused with status 0x06"
		object:          null
		firmware_status: 6
		act: {
			action: "assign"
			object: {tenant: null, family: "dpbp", label: null, interface: null, id: "dpbp.7"}
			peer: null
			in: {id: "dprc.2", label: null}
		}
	}]
	undone: [{
		action: "connect"
		object: {tenant: null, family: "dpni", label: null, interface: null, id: "dpni.3"}
		peer: {tenant: null, family: "dpmac", label: null, interface: null, id: "dpmac.4"}
		in: {id: "dprc.1", label: null}
	}]
	remains: [{
		state:  "clean-on-reboot"
		action: "create"
		object: {tenant: null, family: "dpio", label: null, interface: null, id: "dpio.12"}
		peer:   null
		in: {id: "dprc.1", label: null}
	}, {
		state:  "standing"
		action: "connect"
		object: {tenant: null, family: "dpsw", label: null, interface: 0, id: "dpsw.2"}
		peer: {tenant: null, family: "dpni", label: null, interface: null, id: "dpni.3"}
		in: null
	}]
}
