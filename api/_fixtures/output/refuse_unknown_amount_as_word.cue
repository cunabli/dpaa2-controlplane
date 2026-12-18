// Refused: an unmeasured amount is written as the word "unknown" instead of null. Bound to the
// kind itself: through #Document, cue 0.17.1 reports only the other kinds' conflicts for an
// error inside a null-or-number field.
// expect: document.items.0.ceiling: conflicting values "unknown" and null
package fixtures

import "cunabli.dev/dpaa2/api/output"

document: output.#Capacity & {
	kind:           "capacity"
	schema_version: 1
	items: [{family: "dpsw", ceiling: "unknown", existing: 0, free: null}]
}
