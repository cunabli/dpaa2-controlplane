// Refused: the short line runs past 60 characters.
// expect: command.short: invalid value "Say whether the board matches the intent, and change nothing on it" (out of bound =~"^[ -~]{1,60}$")
package fixtures

import catalogue "cunabli.dev/dpaa2/api/help"

command: catalogue.#Command & {
	short: "Say whether the board matches the intent, and change nothing on it"
}
