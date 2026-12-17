// Refused: the detail holds a newline.
// expect: entry.detail: invalid value "port '{port}':\n{dpmac} is not on this board." (out of bound
package fixtures

import catalogue "cunabli.dev/dpaa2/api/error"

entry: catalogue.#Entry & {
	code:        "E0105"
	name:        "port-mac-not-found"
	summary:     "A port names a dpmac that the board does not have."
	detail:      "port '{port}':\n{dpmac} is not on this board."
	explanation: "The board has no such dpmac."
}
