// Well-formed: an entry the catalogue accepts; guards against a vacuous refusal.
package fixtures

import catalogue "cunabli.dev/dpaa2/api/error"

entry: catalogue.#Entry & {
	code:        "E0002"
	name:        "host-io"
	summary:     "A read or a write on the host failed."
	explanation: "The operating system refused a read.\n\nLook at the path."
}
