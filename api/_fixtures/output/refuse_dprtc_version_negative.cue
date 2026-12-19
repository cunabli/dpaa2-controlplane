// Refused: a version part is below zero.
// expect: document.version.minor:
package fixtures

import "cunabli.dev/dpaa2/api/output"

document: output.#DprtcObject & {
	kind:           "dprtc"
	schema_version: 1
	family:         "dprtc"
	id:             "dprtc.0"
	container:      "dprc.1"
	label:          null
	plugged:        true
	version: {major: 2, minor: -1}
}
