// Refused: two corpus rows share one case id.
// expect: errors._cases: invalid value
package fixtures

import "cunabli.dev/dpaa2/dpaa2"

errors: dpaa2.#ErrorSurface & {
	errno: [{case: "eio", errno: {name: "EIO", number: 5}, restool: {guess: 0x5, message: "m"}, verdict: "ambiguity-preserved", provenance: ["restool.c:298-326"]}]
	policy: [{case: "eio", family: "dpni", restool: "r.", portal: "p.", verdict: "equal", provenance: ["dpni_commands.c:2031"]}]
}
