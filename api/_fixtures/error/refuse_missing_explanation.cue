// Refused: the entry has no explanation.
// expect: entry.explanation: incomplete value
package fixtures

import catalogue "cunabli.dev/dpaa2/api/error"

entry: catalogue.#Entry & {
	code:    "E0002"
	name:    "host-io"
	summary: "A read or a write on the host failed."
}
