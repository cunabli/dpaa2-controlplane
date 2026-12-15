// Refused: the name is not lower-case words joined by dashes.
// expect: entry.name: invalid value "Host_IO" (out of bound
package fixtures

import catalogue "cunabli.dev/dpaa2/api/error"

entry: catalogue.#Entry & {
	code:        "E0002"
	name:        "Host_IO"
	summary:     "A read or a write on the host failed."
	explanation: "The operating system refused a read."
}
