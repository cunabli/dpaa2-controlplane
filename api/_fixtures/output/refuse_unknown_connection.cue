// Refused: a dpni names a connection state the schema does not know. Bound to the kind itself:
// through #Document, an error inside an enumerated field is reported only as the other
// kinds' conflicts.
// expect: document.connection: conflicting values "connected" and "link is up"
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
	connection:     "link is up"
	peer:           null
	link:           null
	driver:         null
	interface:      null
	attributes:     null
}
