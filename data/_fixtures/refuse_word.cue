// Refused: the authored word is not (base << 4) | version.
// expect: verb.word: conflicting values 5489 and 5490
package fixtures

import "cunabli.dev/dpaa2/dpaa2"

verb: dpaa2.#Verb & {id: "dprc.assign", base: 0x157, version: 1, word: 0x1572}
