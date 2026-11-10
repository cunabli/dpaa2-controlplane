// Refused: a ledger row names a verb no family catalogues.
// expect: ledger.rows."dpni.bogus".version: undefined field: "dpni.bogus"
package fixtures

import "cunabli.dev/dpaa2/dpaa2"

verbs: [ID=string]: dpaa2.#Verb & {id: ID}
verbs: "dpni.open": {base: 0x801, version: 1}
ledger: dpaa2.#Ledger & {"verbs": verbs, rows: {"dpni.open": backend: "restool", "dpni.bogus": backend: "restool"}}
