// Well-formed facts the schema accepts; guards against a vacuous refusal.
package fixtures

import "cunabli.dev/dpaa2/dpaa2"

pin: dpaa2.#Provenance & {
	kernel: {
		describe:    "lf-6.6.52-2.2.0-34-gf3ce2b8e0aec"
		head:        "f3ce2b8e0aec72f954cc88db8461cab6b3232e27"
		uapi_commit: "a2ad5533f862c7f7718edf8ff06c779b997fe651"
	}
	restool: {
		tag:    "lf-6.6.52-2.2.0"
		commit: "d9fbfc68018c8dbe33bdf236dc6b4c02f15aa6e1"
	}
}

verbs: [ID=string]: dpaa2.#Verb & {id: ID}
verbs: "dprc.assign": {base: 0x157, version: 1, word: 0x1571}
verbs: "dpni.open": {base: 0x801, version: 1}

whitelist: [...dpaa2.#WhitelistRow] & [
	{name: "DPRC_ASSIGN", value: 0x1570, mask: 0xfff0, size: 40, token: true, cap_net_admin: true, check_module_id: false, provenance: pin
		portal_backed: true
		evidence: [{id: "fixture/capture@L1", file: "models/board/fixture.log", line: 1, provenance: pin}]
	},
	{name: "CLOSE", value: 0x8000, mask: 0xfff0, size: 8, token: true, cap_net_admin: false, check_module_id: false, provenance: pin},
	{name: "OPEN", value: 0x8000, mask: 0xfc00, size: 12, token: false, cap_net_admin: false, check_module_id: true, provenance: pin},
]

resolution: dpaa2.#Resolution & {"verbs": verbs, "whitelist": whitelist}

ledger: dpaa2.#Ledger & {"verbs": verbs, rows: {
	"dprc.assign": {backend: "portal", version: 1
		evidence: [{id: "fixture/capture@L1", file: "models/board/fixture.log", line: 1, provenance: pin}]
	}
	"dpni.open": {backend: "restool"}
}}

errors: dpaa2.#ErrorSurface & {
	errno: [
		{case: "eperm-capability-held", errno: {name: "EPERM", number: 1}, capability_held: true, restool: {guess: 0x4, message: "MC error: No privilege (status 0x4)"}, verdict: "equal", provenance: ["restool.c:298-326"]
			evidence: [{id: "fixture/capture@L1", file: "models/board/fixture.log", line: 1, provenance: pin}]
		},
		{case: "ebusy", errno: {name: "EBUSY", number: 16}, restool: {guess: 0xa, message: "MC error: Device is busy (status 0xa)"}, verdict: "kernel-or-firmware-busy", candidates: transport: "busy", provenance: ["restool.c:298-326"]},
		{case: "enoent", errno: {name: "ENOENT", number: 2}, restool: {guess: "none", message: "MC error: Unknown MC error (status 0xfffffffe)"}, verdict: "never-reached-the-firmware", provenance: ["restool.c:298-326"]},
	]
	policy: [{case: "dpni-no-mac-filter", family: "dpni", restool: "exits 0.", portal: "refuses.", verdict: "typed-over-silent-success", provenance: ["dpni_commands.c:2031-2041"]}]
}
