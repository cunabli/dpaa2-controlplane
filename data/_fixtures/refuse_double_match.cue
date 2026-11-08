// Refused: a driven verb matches two whitelist rows, so resolution hangs
// on table order.
// expect: resolution.candidates."dpsw.get_taildrop": invalid value ["DPSW_GET_TAILDROP","DPSW_SET_TAILDROP"]
package fixtures

import "cunabli.dev/dpaa2/dpaa2"

pin: dpaa2.#Provenance & {
	kernel: {describe: "k", head: "f3ce2b8e0aec72f954cc88db8461cab6b3232e27", uapi_commit: "a2ad5533f862c7f7718edf8ff06c779b997fe651"}
	restool: {tag: "r", commit: "d9fbfc68018c8dbe33bdf236dc6b4c02f15aa6e1"}
}

resolution: dpaa2.#Resolution & {
	verbs: "dpsw.get_taildrop": {id: "dpsw.get_taildrop", base: 0x0a8, version: 1}
	whitelist: [
		{name: "DPSW_GET_TAILDROP", value: 0x0a80, mask: 0xfff0, size: 14, token: true, cap_net_admin: false, check_module_id: false, provenance: pin},
		{name: "DPSW_SET_TAILDROP", value: 0x0a80, mask: 0xfff0, size: 24, token: true, cap_net_admin: true, check_module_id: false, provenance: pin},
	]
}
