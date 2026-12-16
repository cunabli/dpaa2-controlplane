// Refused: a trace frame is not 128 lowercase hex digits.
// expect: trace.attempts.0.command: invalid value "ABCD"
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
		command:    "ABCD"
		outcome: answered: "00000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000"
	}]
}
