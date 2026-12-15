// Refused: the summary holds a newline.
// expect: entry.summary: invalid value "A read or a write\non the host failed." (out of bound
package fixtures

import catalogue "cunabli.dev/dpaa2/api/error"

entry: catalogue.#Entry & {
	code:        "E0002"
	name:        "host-io"
	summary:     "A read or a write\non the host failed."
	explanation: "The operating system refused a read."
}
