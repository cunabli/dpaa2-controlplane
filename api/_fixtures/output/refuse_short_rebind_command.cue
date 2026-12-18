// Refused: a pending rebind names a command short of its words. Bound to the kind itself:
// through #Document, cue 0.17.1 reports only the other kinds' conflicts for an error inside
// the null-or-list disjunction.
// expect: document.pending_rebind.0.rebind_with: incompatible list lengths (3 and 4)
package fixtures

import "cunabli.dev/dpaa2/api/output"

document: output.#IntentStatus & {
	kind:           "intent_status"
	schema_version: 1
	status:         "converged"
	backend:        "ledger"
	ports: []
	changes: []
	drift: []
	assertions: []
	pending_rebind: [{
		container: {id: "dprc.2", label: "router"}
		tenant: "router"
		rebind_with: ["dpaa2ctl", "intent", "apply"]
	}]
	routes: []
}
