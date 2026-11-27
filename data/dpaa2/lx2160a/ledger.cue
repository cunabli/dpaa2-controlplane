// Authored campaign state: the mc-portal-backend migration ledger, seeded
// once from the verb catalogue. Edit by hand: a backend flip to "portal"
// cites gate evidence (ADR-0026; mc-portal-backend design D5, D8).
package lx2160a

import "cunabli.dev/dpaa2/dpaa2"

// One row per catalogued verb; the version comes from the catalogue.
_ledger: dpaa2.#Ledger & {"verbs": dpaa2.verbs, "rows": _ledger_rows}
ledger: _ledger.rows

// The V-FLIP-DPIO-1 rev3 sitting's candidate-leg attempt line: the portal
// sent dpio.create live and the referee paired it byte-equal with the tap.
_dpio_sitting: dpaa2.#Evidence & {
	id:         "V-FLIP-DPIO-1/rev3-transcript@L46"
	file:       "models/board/V-FLIP-DPIO-1/verdicts/rev3-transcript.jsonl"
	line:       46
	provenance: _pin
}

// The same sitting's livediff verdict line: Equal with dpio on the portal,
// the board confirmation every dpio row links.
_dpio_verdict: dpaa2.#Evidence & {
	id:         "V-FLIP-DPIO-1/rev3-transcript@L42"
	file:       "models/board/V-FLIP-DPIO-1/verdicts/rev3-transcript.jsonl"
	line:       42
	provenance: _pin
}

// The V-FLIP-DPMAC-1 rev2 sitting's candidate-leg attempt line: the portal
// sent dpmac.create live and the referee paired it byte-equal with the tap.
_dpmac_sitting: dpaa2.#Evidence & {
	id:         "V-FLIP-DPMAC-1/rev2-transcript@L134"
	file:       "models/board/V-FLIP-DPMAC-1/verdicts/rev2-transcript.jsonl"
	line:       134
	provenance: _pin
}

// The same sitting's livediff verdict line: Equal with dpmac on the portal,
// the board confirmation every dpmac row links.
_dpmac_verdict: dpaa2.#Evidence & {
	id:         "V-FLIP-DPMAC-1/rev2-transcript@L27"
	file:       "models/board/V-FLIP-DPMAC-1/verdicts/rev2-transcript.jsonl"
	line:       27
	provenance: _pin
}

// The V-FLIP-DPNI-1 rev2 sitting's candidate-leg attempt line: the portal
// sent dpni.create live and the referee paired it byte-equal with the tap.
_dpni_sitting: dpaa2.#Evidence & {
	id:         "V-FLIP-DPNI-1/rev2-transcript@L66"
	file:       "models/board/V-FLIP-DPNI-1/verdicts/rev2-transcript.jsonl"
	line:       66
	provenance: _pin
}

// The same sitting's livediff verdict line: Equal with dpni on the portal,
// the board confirmation every dpni row links.
_dpni_verdict: dpaa2.#Evidence & {
	id:         "V-FLIP-DPNI-1/rev2-transcript@L62"
	file:       "models/board/V-FLIP-DPNI-1/verdicts/rev2-transcript.jsonl"
	line:       62
	provenance: _pin
}

// The V-FLIP-DPSW-1 rev1 sitting's candidate-leg attempt line: the portal
// sent dpsw.create live and the referee paired it byte-equal with the tap.
_dpsw_sitting: dpaa2.#Evidence & {
	id:         "V-FLIP-DPSW-1/rev1-transcript@L60"
	file:       "models/board/V-FLIP-DPSW-1/verdicts/rev1-transcript.jsonl"
	line:       60
	provenance: _pin
}

// The same sitting's livediff verdict line: Equal with dpsw on the portal,
// the board confirmation every dpsw row links. Its family observe ran with
// no dpsw resident, so it confirms the create session, not the attributes.
_dpsw_verdict: dpaa2.#Evidence & {
	id:         "V-FLIP-DPSW-1/rev1-transcript@L56"
	file:       "models/board/V-FLIP-DPSW-1/verdicts/rev1-transcript.jsonl"
	line:       56
	provenance: _pin
}

// The V-FLIP-DPDMUX-1 rev1 sitting's candidate-leg attempt line: the portal
// sent dpdmux.create live and the referee paired it byte-equal with the tap.
_dpdmux_sitting: dpaa2.#Evidence & {
	id:         "V-FLIP-DPDMUX-1/rev1-transcript@L48"
	file:       "models/board/V-FLIP-DPDMUX-1/verdicts/rev1-transcript.jsonl"
	line:       48
	provenance: _pin
}

// The same sitting's livediff verdict line: Equal with dpdmux on the portal,
// the board confirmation every dpdmux row links. Its family observe ran with
// no dpdmux resident, so it confirms the create session, not the attributes.
_dpdmux_verdict: dpaa2.#Evidence & {
	id:         "V-FLIP-DPDMUX-1/rev1-transcript@L44"
	file:       "models/board/V-FLIP-DPDMUX-1/verdicts/rev1-transcript.jsonl"
	line:       44
	provenance: _pin
}

// The V-FLIP-DPSECI-1 rev1 sitting's candidate-leg attempt line: the portal
// sent dpseci.create live and the referee paired it byte-equal with the tap.
_dpseci_sitting: dpaa2.#Evidence & {
	id:         "V-FLIP-DPSECI-1/rev1-transcript@L46"
	file:       "models/board/V-FLIP-DPSECI-1/verdicts/rev1-transcript.jsonl"
	line:       46
	provenance: _pin
}

// The same sitting's livediff verdict line: Equal with dpseci on the portal,
// the board confirmation every dpseci row links. Its family observe read the
// boot-resident dpseci.0 live, so it confirms the attributes too.
_dpseci_verdict: dpaa2.#Evidence & {
	id:         "V-FLIP-DPSECI-1/rev1-transcript@L42"
	file:       "models/board/V-FLIP-DPSECI-1/verdicts/rev1-transcript.jsonl"
	line:       42
	provenance: _pin
}

// The V-FLIP-DPCON-1 rev1 sitting's candidate-leg attempt line: the portal
// sent dpcon.create live and the referee paired it byte-equal with the tap.
_dpcon_sitting: dpaa2.#Evidence & {
	id:         "V-FLIP-DPCON-1/rev1-transcript@L69"
	file:       "models/board/V-FLIP-DPCON-1/verdicts/rev1-transcript.jsonl"
	line:       69
	provenance: _pin
}

// The same sitting's livediff verdict line: Equal with dpcon on the portal,
// the board confirmation every dpcon row links. Its family observe read the
// 16 boot-resident dpcon root rows live, so it confirms the attributes too.
_dpcon_verdict: dpaa2.#Evidence & {
	id:         "V-FLIP-DPCON-1/rev1-transcript@L62"
	file:       "models/board/V-FLIP-DPCON-1/verdicts/rev1-transcript.jsonl"
	line:       62
	provenance: _pin
}

// The V-FLIP-DPMCP-1 rev1 sitting's candidate-leg attempt line: the portal
// sent dpmcp.create live and the referee paired it byte-equal with the tap.
_dpmcp_sitting: dpaa2.#Evidence & {
	id:         "V-FLIP-DPMCP-1/rev1-transcript@L69"
	file:       "models/board/V-FLIP-DPMCP-1/verdicts/rev1-transcript.jsonl"
	line:       69
	provenance: _pin
}

// The same sitting's livediff verdict line: Equal with dpmcp on the portal,
// the board confirmation every dpmcp row links. Its family observe read the
// 52 boot-resident dpmcp root rows live, so it confirms the attributes too.
_dpmcp_verdict: dpaa2.#Evidence & {
	id:         "V-FLIP-DPMCP-1/rev1-transcript@L62"
	file:       "models/board/V-FLIP-DPMCP-1/verdicts/rev1-transcript.jsonl"
	line:       62
	provenance: _pin
}

// The V-FLIP-DPBP-1 rev1 sitting's candidate-leg attempt line: the portal
// sent dpbp.create live and the referee paired it byte-equal with the tap.
_dpbp_sitting: dpaa2.#Evidence & {
	id:         "V-FLIP-DPBP-1/rev1-transcript@L69"
	file:       "models/board/V-FLIP-DPBP-1/verdicts/rev1-transcript.jsonl"
	line:       69
	provenance: _pin
}

// The same sitting's livediff verdict line: Equal with dpbp on the portal,
// the board confirmation every dpbp row links. Its family observe read the
// boot-resident dpbp root rows live, so it confirms the attributes too.
_dpbp_verdict: dpaa2.#Evidence & {
	id:         "V-FLIP-DPBP-1/rev1-transcript@L62"
	file:       "models/board/V-FLIP-DPBP-1/verdicts/rev1-transcript.jsonl"
	line:       62
	provenance: _pin
}

_ledger_rows: {
	"dpaiop.close": {backend: "restool"}
	"dpaiop.create": {backend: "restool"}
	"dpaiop.destroy": {backend: "restool"}
	"dpaiop.get_api_version": {backend: "restool"}
	"dpaiop.get_attr": {backend: "restool"}
	"dpaiop.get_sl_version": {backend: "restool"}
	"dpaiop.get_state": {backend: "restool"}
	"dpaiop.open": {backend: "restool"}
	"dpbp.close": {backend: "portal", evidence: [_evidence["V-DPSW-2/capture-06-DPSW-I5-bpid-law--dpbp-info-on-the-BOUND-switch-s-own-dpb@L228"], _dpbp_verdict]}
	"dpbp.create": {backend: "portal", evidence: [_evidence["V-DPDMUX-4/capture-02-step-2-shared-uplink-converge@L6608"], _dpbp_sitting, _dpbp_verdict]}
	"dpbp.destroy": {backend: "portal", evidence: [_evidence["V-DPSW-2/capture-09-teardown--label-scoped--judged---allocator-unbind---unplu@L756"], _dpbp_verdict]}
	"dpbp.get_api_version": {backend: "portal", evidence: [_evidence["V-DPSW-2/capture-06-DPSW-I5-bpid-law--dpbp-info-on-the-BOUND-switch-s-own-dpb@L226"], _dpbp_verdict]}
	"dpbp.get_attr": {backend: "portal", evidence: [_evidence["V-DPSW-2/capture-06-DPSW-I5-bpid-law--dpbp-info-on-the-BOUND-switch-s-own-dpb@L224"], _dpbp_verdict]}
	"dpbp.open": {backend: "portal", evidence: [_evidence["V-DPSW-2/capture-06-DPSW-I5-bpid-law--dpbp-info-on-the-BOUND-switch-s-own-dpb@L222"], _dpbp_verdict]}
	"dpci.close": {backend: "restool"}
	"dpci.create": {backend: "restool"}
	"dpci.destroy": {backend: "restool"}
	"dpci.get_api_version": {backend: "restool"}
	"dpci.get_attr": {backend: "restool"}
	"dpci.get_link_state": {backend: "restool"}
	"dpci.get_peer_attr": {backend: "restool"}
	"dpci.open": {backend: "restool"}
	"dpcon.close": {backend: "portal", evidence: [_evidence["V-HARVEST-1/capture-phase-1-generate-dpl@L208"], _dpcon_verdict]}
	"dpcon.create": {backend: "portal", evidence: [_evidence["V-DPDMUX-4/capture-02-step-2-shared-uplink-converge@L6878"], _dpcon_sitting, _dpcon_verdict]}
	"dpcon.destroy": {backend: "portal", evidence: [_evidence["V-DPSW-5/capture-04-step-3-switched-converge@L10102"], _dpcon_verdict]}
	"dpcon.get_api_version": {backend: "portal", evidence: [_evidence["V-FLIP-DPIO-1/capture-phase-vum-api-version@L728"], _dpcon_verdict]}
	"dpcon.get_attr": {backend: "portal", evidence: [_evidence["V-HARVEST-1/capture-phase-1-generate-dpl@L206"], _dpcon_verdict]}
	"dpcon.open": {backend: "portal", evidence: [_evidence["V-HARVEST-1/capture-phase-1-generate-dpl@L204"], _dpcon_verdict]}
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
	"dpdmux.close": {backend: "portal", evidence: [_evidence["V-DPDMUX-4/capture-03-step-5-status-detail@L2876"], _dpdmux_verdict]}
	"dpdmux.create": {backend: "portal", evidence: [_evidence["V-DPDMUX-4/capture-02-step-2-shared-uplink-converge@L18680"], _dpdmux_sitting, _dpdmux_verdict]}
	"dpdmux.destroy": {backend: "portal", evidence: [_evidence["V-DPDMUX-4/capture-06-step-7-typed-teardown@L10916"], _dpdmux_verdict]}
	"dpdmux.get_api_version": {backend: "portal", evidence: [_evidence["V-DPDMUX-4/capture-03-step-5-status-detail@L2790"], _dpdmux_verdict]}
	"dpdmux.get_attr": {backend: "portal", evidence: [_evidence["V-DPDMUX-4/capture-03-step-5-status-detail@L2788"], _dpdmux_verdict]}
	"dpdmux.get_max_frame_length": {backend: "portal", evidence: [_evidence["V-DPDMUX-4/capture-03-step-5-status-detail@L2794"], _dpdmux_verdict]}
	"dpdmux.if_get_counter": {backend: "portal", evidence: [_evidence["V-DPDMUX-4/capture-03-step-5-status-detail@L2796"], _dpdmux_verdict]}
	"dpdmux.open": {backend: "portal", evidence: [_evidence["V-DPDMUX-4/capture-03-step-5-status-detail@L2786"], _dpdmux_verdict]}
	"dpio.close": {backend: "portal", evidence: [_evidence["V-HARVEST-1/capture-phase-1-generate-dpl@L304"], _dpio_verdict]}
	"dpio.create": {backend: "portal", evidence: [_evidence["V-DPDMUX-4/capture-02-step-2-shared-uplink-converge@L15644"], _dpio_sitting, _dpio_verdict]}
	"dpio.destroy": {backend: "portal", evidence: [_evidence["V-HARVEST-1/capture-phase-4-dpio-dpseci@L342"], _dpio_verdict]}
	"dpio.get_api_version": {backend: "portal", evidence: [_evidence["V-FLIP-DPIO-1/capture-phase-vum-api-version@L346"], _dpio_verdict]}
	"dpio.get_attr": {backend: "portal", evidence: [_evidence["V-HARVEST-1/capture-phase-1-generate-dpl@L302"], _dpio_verdict]}
	"dpio.open": {backend: "portal", evidence: [_evidence["V-HARVEST-1/capture-phase-1-generate-dpl@L300"], _dpio_verdict]}
	"dpmac.close": {backend: "portal", evidence: [_evidence["V-DPSW-5/capture-02-step-1-flat-converge@L282"], _dpmac_verdict]}
	"dpmac.create": {backend: "portal", evidence: [_evidence["V-FLIP-DPMAC-1/capture-probe-recreate@L256"], _dpmac_sitting, _dpmac_verdict]}
	"dpmac.destroy": {backend: "portal", evidence: [_evidence["V-FLIP-DPMAC-1/capture-probe-recreate@L248"], _dpmac_sitting, _dpmac_verdict]}
	"dpmac.get_api_version": {backend: "portal", evidence: [_evidence["V-DPSW-5/capture-02-step-1-flat-converge@L220"], _dpmac_verdict]}
	"dpmac.get_attr": {backend: "portal", evidence: [_evidence["V-DPSW-5/capture-02-step-1-flat-converge@L218"], _dpmac_verdict]}
	"dpmac.get_counter": {backend: "portal", evidence: [_evidence["V-DPSW-5/capture-02-step-1-flat-converge@L240"], _dpmac_verdict]}
	"dpmac.get_mac_addr": {backend: "portal", evidence: [_evidence["V-DPSW-5/capture-02-step-1-flat-converge@L222"], _dpmac_verdict]}
	"dpmac.open": {backend: "portal", evidence: [_evidence["V-DPSW-5/capture-02-step-1-flat-converge@L216"], _dpmac_verdict]}
	"dpmcp.close": {backend: "portal", evidence: [_evidence["V-HARVEST-1/capture-phase-1-generate-dpl@L400"], _dpmcp_verdict]}
	"dpmcp.create": {backend: "portal", evidence: [_evidence["V-DPDMUX-4/capture-02-step-2-shared-uplink-converge@L5434"], _dpmcp_sitting, _dpmcp_verdict]}
	"dpmcp.destroy": {backend: "portal", evidence: [_evidence["V-DPSW-2/capture-09-teardown--label-scoped--judged---allocator-unbind---unplu@L1278"], _dpmcp_verdict]}
	"dpmcp.get_api_version": {backend: "portal", evidence: [_evidence["V-FLIP-DPIO-1/capture-phase-vum-api-version@L972"], _dpmcp_verdict]}
	"dpmcp.get_attr": {backend: "portal", evidence: [_evidence["V-HARVEST-1/capture-phase-1-generate-dpl@L398"], _dpmcp_verdict]}
	"dpmcp.open": {backend: "portal", evidence: [_evidence["V-HARVEST-1/capture-phase-1-generate-dpl@L396"], _dpmcp_verdict]}
	"dpmng.get_version": {backend: "restool"}
	"dpni.close": {backend: "portal", evidence: [_evidence["V-DPDMUX-4/capture-01-step-1-staging-dry-run@L1376"], _dpni_verdict]}
	"dpni.create": {backend: "portal", evidence: [_evidence["V-DPDMUX-4/capture-02-step-2-shared-uplink-converge@L13990"], _dpni_sitting, _dpni_verdict]}
	"dpni.destroy": {backend: "portal", evidence: [_evidence["V-DPDMUX-4/capture-06-step-7-typed-teardown@L12962"], _dpni_verdict]}
	"dpni.get_api_version": {backend: "portal", evidence: [_evidence["V-DPDMUX-4/capture-01-step-1-staging-dry-run@L1352"], _dpni_verdict]}
	"dpni.get_attr": {backend: "portal", evidence: [_evidence["V-DPDMUX-4/capture-01-step-1-staging-dry-run@L1350"], _dpni_verdict]}
	"dpni.get_link_state": {backend: "portal", evidence: [_evidence["V-DPDMUX-4/capture-01-step-1-staging-dry-run@L1354"], _dpni_verdict]}
	"dpni.get_max_frame_length": {backend: "portal", evidence: [_evidence["V-DPDMUX-4/capture-01-step-1-staging-dry-run@L1360"], _dpni_verdict]}
	"dpni.get_prim_mac": {backend: "portal", evidence: [_evidence["V-DPDMUX-4/capture-01-step-1-staging-dry-run@L1358"], _dpni_verdict]}
	"dpni.get_statistics": {backend: "portal", evidence: [_evidence["V-DPDMUX-4/capture-01-step-1-staging-dry-run@L1362"], _dpni_verdict]}
	"dpni.open": {backend: "portal", evidence: [_evidence["V-DPDMUX-4/capture-01-step-1-staging-dry-run@L1348"], _dpni_verdict]}
	"dpni.set_prim_mac": {backend: "portal", evidence: [_evidence["V-HARVEST-1/capture-phase-2-set-prim-mac@L58"], _dpni_verdict]}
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
	"dpseci.close": {backend: "portal", evidence: [_evidence["V-DPDMUX-4/capture-03-step-5-status-detail@L3846"], _dpseci_verdict]}
	"dpseci.create": {backend: "portal", evidence: [_evidence["V-HARVEST-1/capture-phase-4-dpio-dpseci@L14"], _dpseci_sitting, _dpseci_verdict]}
	"dpseci.destroy": {backend: "portal", evidence: [_evidence["V-HARVEST-1/capture-phase-4-dpio-dpseci@L410"], _dpseci_verdict]}
	"dpseci.get_api_version": {backend: "portal", evidence: [_evidence["V-DPDMUX-4/capture-03-step-5-status-detail@L3812"], _dpseci_verdict]}
	"dpseci.get_attr": {backend: "portal", evidence: [_evidence["V-DPDMUX-4/capture-03-step-5-status-detail@L3810"], _dpseci_verdict]}
	"dpseci.get_tx_queue": {backend: "portal", evidence: [_evidence["V-DPDMUX-4/capture-03-step-5-status-detail@L3814"], _dpseci_verdict]}
	"dpseci.open": {backend: "portal", evidence: [_evidence["V-DPDMUX-4/capture-03-step-5-status-detail@L3808"], _dpseci_verdict]}
	"dpsw.close": {backend: "portal", evidence: [_evidence["V-DPSW-2/capture-03-DPSW-I3-I9--pre-bind-dpsw-info--reset-scope-BEFORE----bou@L292"], _dpsw_verdict]}
	"dpsw.create": {backend: "portal", evidence: [_evidence["V-DPSW-2/capture-02-DPSW-I3-I9-defer-face--create-the-bindable-reference-dpsw@L50"], _dpsw_sitting, _dpsw_verdict]}
	"dpsw.destroy": {backend: "portal", evidence: [_evidence["V-DPSW-2/capture-09-teardown--label-scoped--judged---allocator-unbind---unplu@L258"], _dpsw_verdict]}
	"dpsw.get_api_version": {backend: "portal", evidence: [_evidence["V-DPSW-2/capture-03-DPSW-I3-I9--pre-bind-dpsw-info--reset-scope-BEFORE----bou@L226"], _dpsw_verdict]}
	"dpsw.get_attr": {backend: "portal", evidence: [_evidence["V-DPSW-2/capture-03-DPSW-I3-I9--pre-bind-dpsw-info--reset-scope-BEFORE----bou@L224"], _dpsw_verdict]}
	"dpsw.if_get_counter": {backend: "portal", evidence: [_evidence["V-DPSW-2/capture-03-DPSW-I3-I9--pre-bind-dpsw-info--reset-scope-BEFORE----bou@L234"], _dpsw_verdict]}
	"dpsw.if_get_max_frame_length": {backend: "portal", evidence: [_evidence["V-DPSW-2/capture-03-DPSW-I3-I9--pre-bind-dpsw-info--reset-scope-BEFORE----bou@L232"], _dpsw_verdict]}
	"dpsw.if_get_taildrop": {backend: "portal", evidence: [_evidence["V-DPSW-2/capture-03-DPSW-I3-I9--pre-bind-dpsw-info--reset-scope-BEFORE----bou@L230"], _dpsw_verdict]}
	"dpsw.open": {backend: "portal", evidence: [_evidence["V-DPSW-2/capture-03-DPSW-I3-I9--pre-bind-dpsw-info--reset-scope-BEFORE----bou@L222"], _deadopen_capture, _dpsw_verdict]}
}
