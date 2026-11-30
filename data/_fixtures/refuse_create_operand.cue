// Refused: a create operand outside its create domain.
// expect: create.dpci.num_of_priorities: invalid value 3 (out of bound <=2)
package fixtures

import "cunabli.dev/dpaa2/dpaa2"

create: dpaa2.#CreateOperands & {
	dpci: num_of_priorities: 3
	dpdcei: {engine: "compression", priority: 1}
	dpdmai: {priorities: [1, 1], num_queues: 1}
}
