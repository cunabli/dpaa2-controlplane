// Refused: an authored ledger version disagrees with the catalogue.
// expect: ledger.rows."dpni.open".version: conflicting values
package fixtures

import "cunabli.dev/dpaa2/dpaa2"

verbs: [ID=string]: dpaa2.#Verb & {id: ID}
verbs: "dpni.open": {base: 0x801, version: 1}
ledger: dpaa2.#Ledger & {"verbs": verbs, rows: "dpni.open": {backend: "restool", version: 2}}
