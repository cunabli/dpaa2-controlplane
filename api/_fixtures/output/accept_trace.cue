// Well-formed: a trace file with an answered and a refused attempt; guards against a vacuous refusal.
package fixtures

import "cunabli.dev/dpaa2/api/output"

trace: output.#Trace & {
	kind:           "trace"
	schema_version: 1
	attempts: [{
		seq:        0
		family:     "dprc"
		verb:       "open"
		provenance: "observed_live"
		command:    "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
		outcome: answered: "00000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000"
	}, {
		seq:        1
		family:     "dprc"
		verb:       "close"
		provenance: "observed_live"
		command:    "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
		outcome: refused: errno: 16
	}]
}
