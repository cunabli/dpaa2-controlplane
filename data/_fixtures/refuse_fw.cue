// Refused: a platform fact pinned off the reference firmware.
// expect: verb.mc_fw_version: conflicting values "10.39.0" and "10.37.0"
package fixtures

import "cunabli.dev/dpaa2/dpaa2"

verb: dpaa2.#Verb & {id: "dprc.assign", base: 0x157, version: 1, mc_fw_version: "10.37.0"}
