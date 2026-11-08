// Refused: an invocation call names a verb no family declares.
// expect: invocation.calls.0.verb:
package fixtures

import "cunabli.dev/dpaa2/dpaa2"

invocation: dpaa2.#CataloguedInvocation & {key: "ls-addni", table: "adapter", note: "n", claim: "read", calls: [{flib: "dpni_bogus", verb: "dpni.bogus"}]}
