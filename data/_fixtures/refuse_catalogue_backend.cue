// Refused: the platform-neutral catalogue carries a backend disposition.
// expect: verb.backend: field not allowed
package fixtures

import "cunabli.dev/dpaa2/dpaa2"

verb: dpaa2.#Verb & {id: "dpaiop.get_attributes", base: 0x004, version: 1, backend: "unreachable"}
