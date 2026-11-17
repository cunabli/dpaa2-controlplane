// Refused: an errno row records a verdict outside the closed class list.
// expect: errors.errno.0.verdict: 4 errors in empty disjunction
package fixtures

import "cunabli.dev/dpaa2/dpaa2"

errors: dpaa2.#ErrorSurface & {errno: [{case: "eio", errno: {name: "EIO", number: 5}, restool: {guess: 0x5, message: "m"}, verdict: "kernel-said-so", provenance: ["restool.c:298-326"]}]}
