// Well-formed: a command the catalogue accepts; guards against a vacuous refusal.
package fixtures

import catalogue "cunabli.dev/dpaa2/api/help"

command: catalogue.#Command & {
	short: "Say whether the board matches the intent"
	long:  "Status changes nothing.\n\nIt exits 1 when the board differs."
	options: config: short: "Read the intent from this file"
}
