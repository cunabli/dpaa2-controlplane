// Refused: a DPL-born custody is written in the library's variant spelling.
// expect: document.custody:
package fixtures

import "cunabli.dev/dpaa2/api/output"

document: output.#PoolObject & {
	kind:           "pool_object"
	schema_version: 1
	family:         "dpbp"
	id:             "dpbp.4"
	container:      "dprc.1"
	label:          null
	plugged:        true
	custody:        "DplBorn"
}
