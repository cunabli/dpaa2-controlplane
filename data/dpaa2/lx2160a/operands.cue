// The tier-C create operands the verify harness drives, the same values the
// offline byte-differential pins
// (crates/dpaa2-verify/tests/lifecycle_families_differential.rs; tier-c-families design
// D8, D15). Edit by hand; the verify adapter reads the export.
package lx2160a

import "cunabli.dev/dpaa2/dpaa2"

create_operands: dpaa2.#CreateOperands & {
	dpci: num_of_priorities: 2
	dpdcei: {engine: "decompression", priority: 3}
	dpdmai: {priorities: [4, 5], num_queues: 2}
}
