// Refused: an errno row cites no provenance.
// expect: errors.errno.0.provenance: field is required but not present
package fixtures

import "cunabli.dev/dpaa2/dpaa2"

errors: dpaa2.#ErrorSurface & {errno: [{case: "eio", errno: {name: "EIO", number: 5}, restool: {guess: 0x5, message: "m"}, verdict: "ambiguity-preserved"}]}
