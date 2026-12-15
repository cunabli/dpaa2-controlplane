// Refused: the code is not E and four digits.
// expect: entry.code: invalid value "E12" (out of bound
package fixtures

import catalogue "cunabli.dev/dpaa2/api/error"

entry: catalogue.#Entry & {
	code:        "E12"
	name:        "host-io"
	summary:     "A read or a write on the host failed."
	explanation: "The operating system refused a read."
}
