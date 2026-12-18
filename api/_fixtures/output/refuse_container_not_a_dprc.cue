// Refused: a container is named by something other than its dprc id.
// expect: document.containers.0.container: invalid value "router"
package fixtures

import "cunabli.dev/dpaa2/api/output"

document: output.#Document & {
	kind:           "objects"
	schema_version: 1
	containers: [{
		index:     1
		container: "router"
		holder:    null
		root:      true
		options:   null
		label:     null
		state:     null
		objects: []
	}]
}
