// Refused: a link state the board could not read is a failure, never a null link.
// expect: document.link:
package fixtures

import "cunabli.dev/dpaa2/api/output"

document: output.#DpniObject & {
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
	link:           null
	driver:         null
	interface:      null
	attributes:     null
}
