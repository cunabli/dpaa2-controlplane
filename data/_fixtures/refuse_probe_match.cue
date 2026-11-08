// Refused: a raw probe whose word crosses a whitelist row (0x8001 matches
// CLOSE), so the kernel would accept what the probe exists to show refused.
// expect: isolation.candidates."dprc.close_probe": invalid value ["CLOSE"]
package fixtures

import "cunabli.dev/dpaa2/dpaa2"

pin: dpaa2.#Provenance & {
	kernel: {describe: "k", head: "f3ce2b8e0aec72f954cc88db8461cab6b3232e27", uapi_commit: "a2ad5533f862c7f7718edf8ff06c779b997fe651"}
	restool: {tag: "r", commit: "d9fbfc68018c8dbe33bdf236dc6b4c02f15aa6e1"}
}

isolation: dpaa2.#ProbeIsolation & {
	probes: "dprc.close_probe": {id: "dprc.close_probe", base: 0x800, version: 1}
	whitelist: [
		{name: "CLOSE", value: 0x8000, mask: 0xfff0, size: 8, token: true, cap_net_admin: false, check_module_id: false, provenance: pin},
	]
}
