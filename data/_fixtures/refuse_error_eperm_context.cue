// Refused: an EPERM row omits whether the capability is held.
// expect: errors.errno.0.capability_held: field is required but not present
package fixtures

import "cunabli.dev/dpaa2/dpaa2"

errors: dpaa2.#ErrorSurface & {errno: [{case: "eperm", errno: {name: "EPERM", number: 1}, restool: {guess: 0x4, message: "m"}, verdict: "equal", provenance: ["restool.c:298-326"]}]}
