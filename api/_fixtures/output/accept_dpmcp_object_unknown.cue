// Well-formed: an unlabelled command portal read with no configuration file.
package fixtures

import "cunabli.dev/dpaa2/api/output"

document: output.#Document & {
	kind:           "dpmcp"
	schema_version: 1
	family:         "dpmcp"
	id:             "dpmcp.4"
	container:      "dprc.1"
	label:          null
	plugged:        false
	custody:        null
}
