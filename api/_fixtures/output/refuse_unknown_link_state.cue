// Refused: a dpni names a link state the schema does not know. Bound to the kind itself:
// through #Document, an error inside an enumerated field is reported only as the other
// kinds' conflicts.
// expect: document.link: conflicting values "down" and "Up"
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
	connection:     null
	peer:           null
	link:           "Up"
	driver:         null
	interface:      null
	attributes:     null
}
