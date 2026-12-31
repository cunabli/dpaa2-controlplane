// Well-formed: a real-time clock whose version restool did not print.
package fixtures

import "cunabli.dev/dpaa2/api/output"

document: output.#Document & {
	kind:           "dprtc"
	schema_version: 1
	family:         "dprtc"
	id:             "dprtc.0"
	container:      "dprc.1"
	label:          "clock0"
	plugged:        false
	driver:         null
	version:        null
}
