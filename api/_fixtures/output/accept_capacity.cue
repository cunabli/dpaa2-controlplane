// Well-formed: a capacity document with a measured ceiling and a counted free amount.
package fixtures

import "cunabli.dev/dpaa2/api/output"

document: output.#Document & {
	kind:           "capacity"
	schema_version: 1
	items: [
		{family: "dpni", ceiling: 18, existing: 4, free: null},
		{family: "dpbp", ceiling: null, existing: 12, free: 51},
	]
}
