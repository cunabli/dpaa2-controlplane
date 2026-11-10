// Refused: a portal ledger row carries no evidence.
// expect: ledger.rows."dpni.open".evidence: invalid value []
package fixtures

import "cunabli.dev/dpaa2/dpaa2"

verbs: [ID=string]: dpaa2.#Verb & {id: ID}
verbs: "dpni.open": {base: 0x801, version: 1}
ledger: dpaa2.#Ledger & {"verbs": verbs, rows: "dpni.open": backend: "portal"}
