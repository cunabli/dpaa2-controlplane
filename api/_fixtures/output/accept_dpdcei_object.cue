// Well-formed: a compression engine read in full.
package fixtures

import "cunabli.dev/dpaa2/api/output"

document: output.#Document & {
	kind:           "dpdcei"
	schema_version: 1
	family:         "dpdcei"
	id:             "dpdcei.0"
	container:      "dprc.1"
	label:          null
	plugged:        true
	engine:         "compression"
	priority:       null
}
