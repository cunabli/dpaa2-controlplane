// Refused: an unreachable ledger row carries no structural proof.
// expect: ledger.rows."dpaiop.get_attributes".evidence: invalid value []
package fixtures

import "cunabli.dev/dpaa2/dpaa2"

verbs: [ID=string]: dpaa2.#Verb & {id: ID}
verbs: "dpaiop.get_attributes": {base: 0x004, version: 1}
ledger: dpaa2.#Ledger & {"verbs": verbs, rows: "dpaiop.get_attributes": backend: "unreachable"}
