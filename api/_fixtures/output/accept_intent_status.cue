// Well-formed: a diverged status with a pending rebind; guards against a vacuous refusal.
package fixtures

import "cunabli.dev/dpaa2/api/output"

document: output.#Document & {
	kind:           "intent_status"
	schema_version: 1
	status:         "diverged"
	backend:        "ledger"
	ports: [{
		port:   "lan1"
		object: null
		peer: {tenant: null, family: "dpmac", label: null, interface: null, id: "dpmac.5"}
		state:       "absent"
		interface:   null
		rename_with: null
	}]
	changes: []
	drift: [{
		object: {tenant: null, family: "dpni", label: null, interface: null, id: "dpni.3"}
		attribute: "num_queues"
		detail:    "wanted 8 observed 4"
	}]
	assertions: []
	pending_rebind: [{
		container: {id: "dprc.2", label: "router"}
		tenant: "router"
		rebind_with: ["dpaa2ctl", "intent", "apply", "--allow=disruptive"]
	}]
	routes: []
}
