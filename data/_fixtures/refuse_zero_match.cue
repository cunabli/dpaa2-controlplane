// Refused: a driven verb matches no whitelist row (a CHECK_MODULE_ID row
// skips module field 0).
// expect: resolution.candidates."dpni.set_tx_confirmation_mode": invalid value []
package fixtures

import "cunabli.dev/dpaa2/dpaa2"

pin: dpaa2.#Provenance & {
	kernel: {describe: "k", head: "f3ce2b8e0aec72f954cc88db8461cab6b3232e27", uapi_commit: "a2ad5533f862c7f7718edf8ff06c779b997fe651"}
	restool: {tag: "r", commit: "d9fbfc68018c8dbe33bdf236dc6b4c02f15aa6e1"}
}

resolution: dpaa2.#Resolution & {
	verbs: "dpni.set_tx_confirmation_mode": {id: "dpni.set_tx_confirmation_mode", base: 0x266, version: 1}
	verbs: "dprc.bogus": {id: "dprc.bogus", base: 0x800, version: 5}
	whitelist: [
		{name: "OPEN", value: 0x8000, mask: 0xfc00, size: 12, token: false, cap_net_admin: false, check_module_id: true, provenance: pin},
	]
}
