// Refused: a firmware version part is below zero.
// expect: document.firmware.minor: invalid value -1 (out of bound >=0)
package fixtures

import "cunabli.dev/dpaa2/api/output"

document: output.#Document & {
	kind:           "firmware_version"
	schema_version: 1
	firmware: {major: 10, minor: -1, revision: 0}
	built_for: {major: 10, minor: 39, revision: 0}
}
