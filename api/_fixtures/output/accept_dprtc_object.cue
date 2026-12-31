// Well-formed: a real-time clock read in full.
package fixtures

import "cunabli.dev/dpaa2/api/output"

document: output.#Document & {
	kind:           "dprtc"
	schema_version: 1
	family:         "dprtc"
	id:             "dprtc.0"
	container:      "dprc.1"
	label:          null
	plugged:        true
	driver:         "ptp_dpaa2"
	version: {major: 2, minor: 1}
}
