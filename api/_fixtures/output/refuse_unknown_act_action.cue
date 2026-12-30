// Refused: the act a failed command names does a thing the schema does not know. Bound to
// the kind itself: through #Document, an error inside an enumerated field is reported only as
// the other kinds' conflicts.
// expect: document.errors.0.act.action: 9 errors in empty disjunction
package fixtures

import "cunabli.dev/dpaa2/api/output"

document: output.#Error & {
	kind:           "error"
	schema_version: 1
	errors: [{
		code:            "E0501"
		name:            "run-rolled-back"
		detail:          "MC command refused with status 0x06"
		object:          null
		firmware_status: 6
		act: {
			action: "plug"
			object: {tenant: null, family: "dpbp", label: null, interface: null, id: "dpbp.7"}
			peer: null
			in: {id: "dprc.2", label: null}
		}
	}]
	undone: []
	remains: []
}
