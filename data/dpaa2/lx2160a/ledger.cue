// Authored campaign state: the mc-portal-backend migration ledger, seeded
// once from the verb catalogue. Edit by hand: a backend flip to "portal"
// cites gate evidence (ADR-0026; mc-portal-backend design D5, D8).
package lx2160a

import "cunabli.dev/dpaa2/dpaa2"

// One row per catalogued verb; the version comes from the catalogue.
_ledger: dpaa2.#Ledger & {"verbs": dpaa2.verbs, "rows": _ledger_rows}
ledger: _ledger.rows

_ledger_rows: {
	"dpaiop.close": {backend: "restool"}
	"dpaiop.create": {backend: "restool"}
	"dpaiop.destroy": {backend: "restool"}
	"dpaiop.get_api_version": {backend: "restool"}
	"dpaiop.get_attr": {backend: "restool"}
	"dpaiop.get_sl_version": {backend: "restool"}
	"dpaiop.get_state": {backend: "restool"}
	"dpaiop.open": {backend: "restool"}
	"dpbp.close": {backend: "restool"}
	"dpbp.create": {backend: "restool"}
	"dpbp.destroy": {backend: "restool"}
	"dpbp.get_api_version": {backend: "restool"}
	"dpbp.get_attr": {backend: "restool"}
	"dpbp.open": {backend: "restool"}
	"dpci.close": {backend: "restool"}
	"dpci.create": {backend: "restool"}
	"dpci.destroy": {backend: "restool"}
	"dpci.get_api_version": {backend: "restool"}
	"dpci.get_attr": {backend: "restool"}
	"dpci.get_link_state": {backend: "restool"}
	"dpci.get_peer_attr": {backend: "restool"}
	"dpci.open": {backend: "restool"}
	"dpcon.close": {backend: "restool"}
	"dpcon.create": {backend: "restool"}
	"dpcon.destroy": {backend: "restool"}
	"dpcon.get_api_version": {backend: "restool"}
	"dpcon.get_attr": {backend: "restool"}
	"dpcon.open": {backend: "restool"}
	"dpdbg.create": {backend: "restool"}
	"dpdbg.destroy": {backend: "restool"}
	"dpdcei.close": {backend: "restool"}
	"dpdcei.create": {backend: "restool"}
	"dpdcei.destroy": {backend: "restool"}
	"dpdcei.get_api_version": {backend: "restool"}
	"dpdcei.get_attr": {backend: "restool"}
	"dpdcei.open": {backend: "restool"}
	"dpdmai.close": {backend: "restool"}
	"dpdmai.create": {backend: "restool"}
	"dpdmai.destroy": {backend: "restool"}
	"dpdmai.get_api_version": {backend: "restool"}
	"dpdmai.get_attr": {backend: "restool"}
	"dpdmai.open": {backend: "restool"}
	"dpdmux.close": {backend: "restool"}
	"dpdmux.create": {backend: "restool"}
	"dpdmux.destroy": {backend: "restool"}
	"dpdmux.get_api_version": {backend: "restool"}
	"dpdmux.get_attr": {backend: "restool"}
	"dpdmux.get_max_frame_length": {backend: "restool"}
	"dpdmux.if_get_counter": {backend: "restool"}
	"dpdmux.open": {backend: "restool"}
	"dpio.close": {backend: "restool"}
	"dpio.create": {backend: "restool"}
	"dpio.destroy": {backend: "restool"}
	"dpio.get_api_version": {backend: "restool"}
	"dpio.get_attr": {backend: "restool"}
	"dpio.open": {backend: "restool"}
	"dpmac.close": {backend: "restool"}
	"dpmac.create": {backend: "restool"}
	"dpmac.destroy": {backend: "restool"}
	"dpmac.get_api_version": {backend: "restool"}
	"dpmac.get_attr": {backend: "restool"}
	"dpmac.get_counter": {backend: "restool"}
	"dpmac.get_mac_addr": {backend: "restool"}
	"dpmac.open": {backend: "restool"}
	"dpmcp.close": {backend: "restool"}
	"dpmcp.create": {backend: "restool"}
	"dpmcp.destroy": {backend: "restool"}
	"dpmcp.get_api_version": {backend: "restool"}
	"dpmcp.get_attr": {backend: "restool"}
	"dpmcp.open": {backend: "restool"}
	"dpmng.get_version": {backend: "restool"}
	"dpni.close": {backend: "restool"}
	"dpni.create": {backend: "restool"}
	"dpni.destroy": {backend: "restool"}
	"dpni.get_api_version": {backend: "restool"}
	"dpni.get_attr": {backend: "restool"}
	"dpni.get_link_state": {backend: "restool"}
	"dpni.get_max_frame_length": {backend: "restool"}
	"dpni.get_prim_mac": {backend: "restool"}
	"dpni.get_statistics": {backend: "restool"}
	"dpni.open": {backend: "restool"}
	"dpni.set_prim_mac": {backend: "restool"}
	"dprc.assign": {backend: "restool"}
	"dprc.close": {backend: "restool"}
	"dprc.connect": {backend: "restool"}
	"dprc.create_cont": {backend: "restool"}
	"dprc.destroy_cont": {backend: "restool"}
	"dprc.disconnect": {backend: "restool"}
	"dprc.get_attr": {backend: "restool"}
	"dprc.get_connection": {backend: "restool"}
	"dprc.get_obj": {backend: "restool"}
	"dprc.get_obj_count": {backend: "restool"}
	"dprc.get_pool": {backend: "restool"}
	"dprc.get_pool_count": {backend: "restool"}
	"dprc.get_res_count": {backend: "restool"}
	"dprc.get_res_ids": {backend: "restool"}
	"dprc.open": {backend: "restool"}
	"dprc.set_locked": {backend: "restool"}
	"dprc.set_obj_label": {backend: "restool"}
	"dprc.unassign": {backend: "restool"}
	"dprtc.close": {backend: "restool"}
	"dprtc.create": {backend: "restool"}
	"dprtc.destroy": {backend: "restool"}
	"dprtc.get_api_version": {backend: "restool"}
	"dprtc.get_attr": {backend: "restool"}
	"dprtc.open": {backend: "restool"}
	"dpseci.close": {backend: "restool"}
	"dpseci.create": {backend: "restool"}
	"dpseci.destroy": {backend: "restool"}
	"dpseci.get_api_version": {backend: "restool"}
	"dpseci.get_attr": {backend: "restool"}
	"dpseci.get_tx_queue": {backend: "restool"}
	"dpseci.open": {backend: "restool"}
	"dpsw.close": {backend: "restool"}
	"dpsw.create": {backend: "restool"}
	"dpsw.destroy": {backend: "restool"}
	"dpsw.get_api_version": {backend: "restool"}
	"dpsw.get_attr": {backend: "restool"}
	"dpsw.if_get_counter": {backend: "restool"}
	"dpsw.if_get_max_frame_length": {backend: "restool"}
	"dpsw.if_get_taildrop": {backend: "restool"}
	"dpsw.open": {backend: "restool"}
}
