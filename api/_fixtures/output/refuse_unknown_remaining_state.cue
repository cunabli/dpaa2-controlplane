// Refused: an act a failed run leaves names a state the schema does not know.
// expect: document.remains.0.state: conflicting values "standing" and "pending-reboot"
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
	}]
	undone: []
	remains: [{
		state:  "pending-reboot"
		action: "create"
		object: {tenant: null, family: "dpio", label: null, interface: null, id: "dpio.12"}
		peer:   null
		in: {id: "dprc.1", label: null}
	}]
}
