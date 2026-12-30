// Well-formed: a dpni a child container holds, its MAC, attributes and what does not apply null.
package fixtures

import "cunabli.dev/dpaa2/api/output"

document: output.#Document & {
	kind:           "dpni"
	schema_version: 1
	family:         "dpni"
	id:             "dpni.4"
	container:      "dprc.2"
	label:          null
	plugged:        true
	mac:            null
	connection:     "disconnected"
	peer:           null
	link:           "down"
	driver:         null
	interface:      null
	attributes:     null
}
