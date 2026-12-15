// Refused: the entry carries a field the catalogue does not define.
// expect: entry.severity: field not allowed
package fixtures

import catalogue "cunabli.dev/dpaa2/api/error"

entry: catalogue.#Entry & {
	code:        "E0002"
	name:        "host-io"
	summary:     "A read or a write on the host failed."
	explanation: "The operating system refused a read."
	severity:    "high"
}
