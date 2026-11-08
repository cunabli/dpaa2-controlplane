// Refused: a portal-backed whitelist row carries no evidence.
// expect: row.evidence: invalid value []
package fixtures

import "cunabli.dev/dpaa2/dpaa2"

pin: dpaa2.#Provenance & {
	kernel: {describe: "k", head: "f3ce2b8e0aec72f954cc88db8461cab6b3232e27", uapi_commit: "a2ad5533f862c7f7718edf8ff06c779b997fe651"}
	restool: {tag: "r", commit: "d9fbfc68018c8dbe33bdf236dc6b4c02f15aa6e1"}
}

row: dpaa2.#WhitelistRow & {name: "DPRC_ASSIGN", value: 0x1570, mask: 0xfff0, size: 40, token: true, cap_net_admin: true, check_module_id: false, provenance: pin, portal_backed: true}
