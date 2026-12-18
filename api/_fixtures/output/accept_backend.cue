// Well-formed: a backend document the schema accepts.
package fixtures

import "cunabli.dev/dpaa2/api/output"

document: output.#Document & {
	kind:           "backend"
	schema_version: 1
	backend:        "auto"
	routes: [{family: "dprc", backend: "portal"}, {family: "dpni", backend: "restool"}]
}
