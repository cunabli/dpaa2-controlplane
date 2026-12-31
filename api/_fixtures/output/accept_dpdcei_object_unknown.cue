// Well-formed: a compression engine whose engine restool did not print.
package fixtures

import "cunabli.dev/dpaa2/api/output"

document: output.#Document & {
	kind:           "dpdcei"
	schema_version: 1
	family:         "dpdcei"
	id:             "dpdcei.1"
	container:      "dprc.2"
	label:          "zip0"
	plugged:        false
	engine:         null
	priority:       null
}
