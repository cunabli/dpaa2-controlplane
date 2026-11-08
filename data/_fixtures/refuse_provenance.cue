// Refused: a whitelist fact omits its provenance pin.
// expect: row.provenance: field is required but not present
package fixtures

import "cunabli.dev/dpaa2/dpaa2"

row: dpaa2.#WhitelistRow & {name: "DPRC_ASSIGN", value: 0x1570, mask: 0xfff0, size: 40, token: true, cap_net_admin: true, check_module_id: false}
