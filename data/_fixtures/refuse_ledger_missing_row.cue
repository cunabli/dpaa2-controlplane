// Refused: a catalogued verb has no ledger row.
// expect: ledger.rows."dpni.close": required field missing: backend
package fixtures

import "cunabli.dev/dpaa2/dpaa2"

verbs: [ID=string]: dpaa2.#Verb & {id: ID}
verbs: "dpni.open": {base: 0x801, version: 1}
verbs: "dpni.close": {base: 0x800, version: 1}
ledger: dpaa2.#Ledger & {"verbs": verbs, rows: "dpni.open": backend: "restool"}
