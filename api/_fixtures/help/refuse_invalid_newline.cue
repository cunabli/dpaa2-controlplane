// Refused: a reason runs past one line.
// expect: command.options.label.invalid.empty: invalid value "the label\nis empty"
package fixtures

import catalogue "cunabli.dev/dpaa2/api/help"

command: catalogue.#Command & {
	short: "Create a container"
	options: label: {
		short: "The label the new container carries"
		invalid: empty: "the label\nis empty"
	}
}
