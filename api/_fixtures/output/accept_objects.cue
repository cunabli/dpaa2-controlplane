// Well-formed: an objects document with the root and one child container.
package fixtures

import "cunabli.dev/dpaa2/api/output"

document: output.#Document & {
	kind:           "objects"
	schema_version: 1
	containers: [{
		index:     1
		container: "dprc.1"
		holder:    null
		root:      true
		options:   null
		label:     null
		state:     null
		objects: [{family: "dprc", id: "dprc.2", plugged: true}]
	}, {
		index:     2
		container: "dprc.2"
		holder:    "dprc.1"
		root:      false
		options: {spawn: true, alloc: true, obj_create: true, topology_changes: false}
		label: "router"
		state: "populated"
		objects: [{family: "dpni", id: "dpni.4", plugged: false}]
	}]
}
