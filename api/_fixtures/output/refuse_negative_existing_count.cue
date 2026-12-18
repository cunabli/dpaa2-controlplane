// Refused: a family's count of existing objects is below zero.
// expect: document.items.0.existing: invalid value -1 (out of bound >=0)
package fixtures

import "cunabli.dev/dpaa2/api/output"

document: output.#Document & {
	kind:           "capacity"
	schema_version: 1
	items: [{family: "dpsw", ceiling: null, existing: -1, free: null}]
}
