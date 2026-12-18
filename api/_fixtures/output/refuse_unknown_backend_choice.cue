// Refused: the backend choice is a word the option does not take. Bound to the kind itself:
// through #Document, cue 0.17.1 reports only the other kinds' conflicts for an error inside
// an enumerated field.
// expect: document.backend: conflicting values "restool" and "ledger"
package fixtures

import "cunabli.dev/dpaa2/api/output"

document: output.#Backend & {
	kind:           "backend"
	schema_version: 1
	backend:        "ledger"
	routes: []
}
