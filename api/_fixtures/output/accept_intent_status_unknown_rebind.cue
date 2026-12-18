// Well-formed: a status whose rebind check the board could not answer.
package fixtures

import "cunabli.dev/dpaa2/api/output"

document: output.#Document & {
	kind:           "intent_status"
	schema_version: 1
	status:         "converged"
	backend:        "ledger"
	ports: []
	changes: []
	drift: []
	assertions: []
	pending_rebind: null
	routes: []
}
