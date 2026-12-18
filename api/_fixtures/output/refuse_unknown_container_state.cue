// Refused: a container names a state the schema does not know. Bound to the kind itself:
// through #Document, cue 0.17.1 reports only the other kinds' conflicts for an error inside
// an enumerated field.
// expect: document.containers.0.state: conflicting values "declared" and "Populated"
package fixtures

import "cunabli.dev/dpaa2/api/output"

document: output.#Objects & {
	kind:           "objects"
	schema_version: 1
	containers: [{
		index:     2
		container: "dprc.2"
		holder:    "dprc.1"
		root:      false
		options: {spawn: true, alloc: true, obj_create: true, topology_changes: false}
		label: "router"
		state: "Populated"
		objects: []
	}]
}
