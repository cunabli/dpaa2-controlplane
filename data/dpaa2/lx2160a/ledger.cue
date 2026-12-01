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

// The V-FLIP-DPRC-1 rev2 sitting's candidate-leg attempt line: the portal
// sent dprc.create_cont live and the referee paired it byte-equal with the tap.
_dprc_sitting: dpaa2.#Evidence & {
	id:         "V-FLIP-DPRC-1/rev2-transcript@L169"
	file:       "models/board/V-FLIP-DPRC-1/verdicts/rev2-transcript.jsonl"
	line:       169
	provenance: _pin
}

// The same sitting's livediff verdict line: Equal with dprc on the portal,
// the board confirmation every dprc row links. Its observe ran the census and
// the family reads, get_connection among them, on both backends with no gap.
_dprc_verdict: dpaa2.#Evidence & {
	id:         "V-FLIP-DPRC-1/rev2-transcript@L46"
	file:       "models/board/V-FLIP-DPRC-1/verdicts/rev2-transcript.jsonl"
	line:       46
	provenance: _pin
}

// The same sitting's candidate lock probe: six steps ok on a scratch dprc
// with dprc on the portal, the label read back.
_dprc_lockprobe: dpaa2.#Evidence & {
	id:         "V-FLIP-DPRC-1/rev2-transcript@L45"
	file:       "models/board/V-FLIP-DPRC-1/verdicts/rev2-transcript.jsonl"
	line:       45
	provenance: _pin
}

// The V-FLIP-DPRC-2 rev1 livediff verdict line: Equal over the connect face
// with dprc on the portal.
_dprc_connect_verdict: dpaa2.#Evidence & {
	id:         "V-FLIP-DPRC-2/rev1-transcript@L52"
	file:       "models/board/V-FLIP-DPRC-2/verdicts/rev1-transcript.jsonl"
	line:       52
	provenance: _pin
}

// The portal's own dprc frames on the candidate legs: transcript attempt
// lines and lock-probe capture lines.
_dprc_witness: [ID=string]: dpaa2.#Evidence & {id: ID, provenance: _pin}
_dprc_witness: {
	"V-FLIP-DPRC-1/rev2-transcript@L168": {file: "models/board/V-FLIP-DPRC-1/verdicts/rev2-transcript.jsonl", line: 168}
	"V-FLIP-DPRC-1/rev2-transcript@L170": {file: "models/board/V-FLIP-DPRC-1/verdicts/rev2-transcript.jsonl", line: 170}
	"V-FLIP-DPRC-1/rev2-transcript@L178": {file: "models/board/V-FLIP-DPRC-1/verdicts/rev2-transcript.jsonl", line: 178}
	"V-FLIP-DPRC-1/rev2-transcript@L179": {file: "models/board/V-FLIP-DPRC-1/verdicts/rev2-transcript.jsonl", line: 179}
	"V-FLIP-DPRC-1/rev2-transcript@L182": {file: "models/board/V-FLIP-DPRC-1/verdicts/rev2-transcript.jsonl", line: 182}
	"V-FLIP-DPRC-1/rev2-transcript@L288": {file: "models/board/V-FLIP-DPRC-1/verdicts/rev2-transcript.jsonl", line: 288}
	"V-FLIP-DPRC-1/rev2-transcript@L635": {file: "models/board/V-FLIP-DPRC-1/verdicts/rev2-transcript.jsonl", line: 635}
	"V-FLIP-DPRC-2/rev1-transcript@L62": {file: "models/board/V-FLIP-DPRC-2/verdicts/rev1-transcript.jsonl", line: 62}
	"V-FLIP-DPRC-2/rev1-transcript@L71": {file: "models/board/V-FLIP-DPRC-2/verdicts/rev1-transcript.jsonl", line: 71}
	"V-FLIP-DPRC-2/rev1-transcript@L77": {file: "models/board/V-FLIP-DPRC-2/verdicts/rev1-transcript.jsonl", line: 77}
	"V-FLIP-DPRC-2/rev1-transcript@L80": {file: "models/board/V-FLIP-DPRC-2/verdicts/rev1-transcript.jsonl", line: 80}
	"V-FLIP-DPRC-1/capture-lockprobe-portal@L4": {file: "models/board/V-FLIP-DPRC-1/corpus/capture-lockprobe-portal.mc", line: 4}
	"V-FLIP-DPRC-1/capture-lockprobe-portal@L218": {file: "models/board/V-FLIP-DPRC-1/corpus/capture-lockprobe-portal.mc", line: 218}
	"V-FLIP-DPRC-1/capture-lockprobe-portal@L426": {file: "models/board/V-FLIP-DPRC-1/corpus/capture-lockprobe-portal.mc", line: 426}
	"V-FLIP-DPRC-1/capture-lockprobe-portal@L642": {file: "models/board/V-FLIP-DPRC-1/corpus/capture-lockprobe-portal.mc", line: 642}
	"V-FLIP-DPRC-1/capture-lockprobe-portal@L1070": {file: "models/board/V-FLIP-DPRC-1/corpus/capture-lockprobe-portal.mc", line: 1070}
}

// The V-TIERC-S1-1 rev4 sitting's candidate-leg attempt line: the portal
// sent dpci.create live and the referee paired it byte-equal with the tap.
_dpci_sitting: dpaa2.#Evidence & {
	id:         "V-TIERC-S1-1/rev4-dpci-transcript@L152"
	file:       "models/board/V-TIERC-S1-1/verdicts/rev4-dpci-transcript.jsonl"
	line:       152
	provenance: _pin
}

// The same sitting's livediff verdict line: Equal with dpci on the portal,
// the board confirmation every dpci row links.
_dpci_verdict: dpaa2.#Evidence & {
	id:         "V-TIERC-S1-1/rev4-dpci-transcript@L32"
	file:       "models/board/V-TIERC-S1-1/verdicts/rev4-dpci-transcript.jsonl"
	line:       32
	provenance: _pin
}

// The V-TIERC-S1-1 rev4 sitting's candidate-leg attempt line: the portal
// sent dpdcei.create live and the referee paired it byte-equal with the tap.
_dpdcei_sitting: dpaa2.#Evidence & {
	id:         "V-TIERC-S1-1/rev4-dpdcei-transcript@L148"
	file:       "models/board/V-TIERC-S1-1/verdicts/rev4-dpdcei-transcript.jsonl"
	line:       148
	provenance: _pin
}

// The same sitting's livediff verdict line: Equal with dpdcei on the portal,
// the board confirmation every dpdcei row links.
_dpdcei_verdict: dpaa2.#Evidence & {
	id:         "V-TIERC-S1-1/rev4-dpdcei-transcript@L28"
	file:       "models/board/V-TIERC-S1-1/verdicts/rev4-dpdcei-transcript.jsonl"
	line:       28
	provenance: _pin
}

// The V-TIERC-S1-1 rev4 sitting's candidate-leg attempt line: the portal
// sent dpdmai.create live and the referee paired it byte-equal with the tap.
_dpdmai_sitting: dpaa2.#Evidence & {
	id:         "V-TIERC-S1-1/rev4-dpdmai-transcript@L58"
	file:       "models/board/V-TIERC-S1-1/verdicts/rev4-dpdmai-transcript.jsonl"
	line:       58
	provenance: _pin
}

// The same sitting's livediff verdict line: Equal with dpdmai on the portal,
// the board confirmation every dpdmai row links.
_dpdmai_verdict: dpaa2.#Evidence & {
	id:         "V-TIERC-S1-1/rev4-dpdmai-transcript@L42"
	file:       "models/board/V-TIERC-S1-1/verdicts/rev4-dpdmai-transcript.jsonl"
	line:       42
	provenance: _pin
}

// The V-TIERC-S1-1 rev4 sitting's candidate-leg attempt line: the portal
// sent dpdbg.create live and the referee paired it byte-equal with the tap.
_dpdbg_sitting: dpaa2.#Evidence & {
	id:         "V-TIERC-S1-1/rev4-dpdbg-transcript@L31"
	file:       "models/board/V-TIERC-S1-1/verdicts/rev4-dpdbg-transcript.jsonl"
	line:       31
	provenance: _pin
}

// The same sitting's livediff verdict line: Equal with dpdbg on the portal,
// the board confirmation every dpdbg row links.
_dpdbg_verdict: dpaa2.#Evidence & {
	id:         "V-TIERC-S1-1/rev4-dpdbg-transcript@L27"
	file:       "models/board/V-TIERC-S1-1/verdicts/rev4-dpdbg-transcript.jsonl"
	line:       27
	provenance: _pin
}

// The V-TIERC-S2-1 rev1 sitting's livediff verdict line: Equal with dpaiop on
// the portal, after every declared dpaiop refusal landed under its tap bracket.
_dpaiop_verdict: dpaa2.#Evidence & {
	id:         "V-TIERC-S2-1/dpaiop-transcript@L22"
	file:       "models/board/V-TIERC-S2-1/record/dpaiop-transcript.jsonl"
	line:       22
	provenance: _pin
}

// The token-bearing dpaiop reads never reach the firmware: no AIOP means no
// object, and the open that would mint the token refuses 0x6.
_dpaiop_untokened: [_dpaiop_i1, _enxio_open_absent]

// The same sitting's dprtc livediff verdict line: Equal with dprtc on the portal.
_dprtc_verdict: dpaa2.#Evidence & {
	id:         "V-TIERC-S2-1/dprtc-transcript@L19"
	file:       "models/board/V-TIERC-S2-1/record/dprtc-transcript.jsonl"
	line:       19
	provenance: _pin
}

// The same sitting's observe differential: the dprtc.0 attribute read, one
// open, get_attr, get_api_version, close session, agreed on both backends.
_dprtc_observe: dpaa2.#Evidence & {
	id:         "V-TIERC-S2-1/dprtc-transcript@L8"
	file:       "models/board/V-TIERC-S2-1/record/dprtc-transcript.jsonl"
	line:       8
	provenance: _pin
}

// The same sitting's attended portal destroy of the DPL-born dprtc.0, applied.
_dprtc_destroy: dpaa2.#Evidence & {
	id:         "V-TIERC-S2-1/dprtc-destroy-transcript@L1"
	file:       "models/board/V-TIERC-S2-1/record/dprtc-destroy-transcript.jsonl"
	line:       1
	provenance: _pin
}

// dprc.get_res_ids is encoded and gated, its instance owed: the verb is
// harness-only, the encoder rests on its header-layout fixture, and the
// corpus names the gap until a sitting banks a 0x15c frame.
_dprc_res_ids_owed: [
	dpaa2.#Evidence & {
		id:         "findings/mc-response-surface@A0"
		file:       "docs/findings/mc-response-surface.md"
		anchor:     "`dprc.get_res_ids` is harness-only (`dprc list`)."
		provenance: _pin
	},
	dpaa2.#Evidence & {
		id:         "dpaa2-hal/get_res_ids_matches_the_header_layout@A0"
		file:       "crates/dpaa2-hal/src/families/dprc.rs"
		anchor:     "fn get_res_ids_matches_the_header_layout()"
		provenance: _pin
	},
	dpaa2.#Evidence & {
		id:         "dpaa2-verify/capture_corpus-UNCOVERED@A0"
		file:       "crates/dpaa2-verify/tests/capture_corpus.rs"
		anchor:     "(\"dprc\", \"get_res_ids\"),"
		provenance: _pin
	},
]

_ledger_rows: {
	"dpaiop.close": {backend: "unreachable", evidence: _dpaiop_untokened}
	"dpaiop.create": {backend: "portal", evidence: [_enxio_create_portal, _dpaiop_verdict]}
	"dpaiop.destroy": {backend: "portal", evidence: [_evidence["V-TIERC-S2-1/capture-refusal-probes-portal-dpaiop-destroy-absent@L5"], _dpaiop_verdict]}
	"dpaiop.get_api_version": {backend: "portal", evidence: [_evidence["V-TIERC-S2-1/capture-refusal-probes-portal-dpaiop-api-version-token0@L3"], _dpaiop_verdict]}
	"dpaiop.get_attr": {backend: "unreachable", evidence: _dpaiop_untokened}
	"dpaiop.get_sl_version": {backend: "unreachable", evidence: _dpaiop_untokened}
	"dpaiop.get_state": {backend: "unreachable", evidence: _dpaiop_untokened}
	"dpaiop.open": {backend: "portal", evidence: [_enxio_open_absent, _dpaiop_verdict]}
	"dpbp.close": {backend: "portal", evidence: [_evidence["V-DPSW-2/capture-06-DPSW-I5-bpid-law--dpbp-info-on-the-BOUND-switch-s-own-dpb@L228"], _dpbp_verdict]}
	"dpbp.create": {backend: "portal", evidence: [_evidence["V-DPDMUX-4/capture-02-step-2-shared-uplink-converge@L6608"], _dpbp_sitting, _dpbp_verdict]}
	"dpbp.destroy": {backend: "portal", evidence: [_evidence["V-DPSW-2/capture-09-teardown--label-scoped--judged---allocator-unbind---unplu@L756"], _dpbp_verdict]}
	"dpbp.get_api_version": {backend: "portal", evidence: [_evidence["V-DPSW-2/capture-06-DPSW-I5-bpid-law--dpbp-info-on-the-BOUND-switch-s-own-dpb@L226"], _dpbp_verdict]}
	"dpbp.get_attr": {backend: "portal", evidence: [_evidence["V-DPSW-2/capture-06-DPSW-I5-bpid-law--dpbp-info-on-the-BOUND-switch-s-own-dpb@L224"], _dpbp_verdict]}
	"dpbp.open": {backend: "portal", evidence: [_evidence["V-DPSW-2/capture-06-DPSW-I5-bpid-law--dpbp-info-on-the-BOUND-switch-s-own-dpb@L222"], _dpbp_verdict]}
	"dpci.close": {backend: "portal", evidence: [_dpci_verdict]}
	"dpci.create": {backend: "portal", evidence: [_dpci_sitting, _dpci_verdict]}
	"dpci.destroy": {backend: "portal", evidence: [_dpci_verdict]}
	"dpci.get_api_version": {backend: "portal", evidence: [_dpci_verdict]}
	"dpci.get_attr": {backend: "portal", evidence: [_dpci_verdict]}
	"dpci.get_link_state": {backend: "portal", evidence: [_dpci_verdict]}
	"dpci.get_peer_attr": {backend: "portal", evidence: [_dpci_verdict]}
	"dpci.open": {backend: "portal", evidence: [_dpci_verdict]}
	"dpcon.close": {backend: "portal", evidence: [_evidence["V-HARVEST-1/capture-phase-1-generate-dpl@L208"], _dpcon_verdict]}
	"dpcon.create": {backend: "portal", evidence: [_evidence["V-DPDMUX-4/capture-02-step-2-shared-uplink-converge@L6878"], _dpcon_sitting, _dpcon_verdict]}
	"dpcon.destroy": {backend: "portal", evidence: [_evidence["V-DPSW-5/capture-04-step-3-switched-converge@L10102"], _dpcon_verdict]}
	"dpcon.get_api_version": {backend: "portal", evidence: [_evidence["V-FLIP-DPIO-1/capture-phase-vum-api-version@L728"], _dpcon_verdict]}
	"dpcon.get_attr": {backend: "portal", evidence: [_evidence["V-HARVEST-1/capture-phase-1-generate-dpl@L206"], _dpcon_verdict]}
	"dpcon.open": {backend: "portal", evidence: [_evidence["V-HARVEST-1/capture-phase-1-generate-dpl@L204"], _dpcon_verdict]}
	"dpdbg.create": {backend: "portal", evidence: [_dpdbg_sitting, _dpdbg_verdict, _evidence["V-TIERC-S1-1/capture-recreate-probe-portal@L5"]]}
	"dpdbg.destroy": {backend: "portal", evidence: [_dpdbg_verdict, _evidence["V-TIERC-S1-1/capture-recreate-probe-portal@L5"]]}
	"dpdcei.close": {backend: "portal", evidence: [_dpdcei_verdict]}
	"dpdcei.create": {backend: "portal", evidence: [_dpdcei_sitting, _dpdcei_verdict]}
	"dpdcei.destroy": {backend: "portal", evidence: [_dpdcei_verdict]}
	"dpdcei.get_api_version": {backend: "portal", evidence: [_dpdcei_verdict]}
	"dpdcei.get_attr": {backend: "portal", evidence: [_dpdcei_verdict]}
	"dpdcei.open": {backend: "portal", evidence: [_dpdcei_verdict]}
	"dpdmai.close": {backend: "portal", evidence: [_dpdmai_verdict]}
	"dpdmai.create": {backend: "portal", evidence: [_dpdmai_sitting, _dpdmai_verdict]}
	"dpdmai.destroy": {backend: "portal", evidence: [_dpdmai_verdict]}
	"dpdmai.get_api_version": {backend: "portal", evidence: [_dpdmai_verdict]}
	"dpdmai.get_attr": {backend: "portal", evidence: [_dpdmai_verdict]}
	"dpdmai.open": {backend: "portal", evidence: [_dpdmai_verdict]}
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
	"dpmng.get_version": {backend: "portal", evidence: [_evidence["V-FLIP-DPIO-1/capture-phase-vum-api-version@L2"], _evidence["V-FLIP-DPIO-1/capture-phase-vum-api-version@L3"]]}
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
	"dprc.assign": {backend: "portal", evidence: [_evidence["V-DPDMUX-4/capture-02-step-2-shared-uplink-converge@L14290"], _dprc_witness["V-FLIP-DPRC-1/rev2-transcript@L288"], _dprc_verdict]}
	"dprc.close": {backend: "portal", evidence: [_evidence["V-DPDMUX-4/capture-00-selftest@L202"], _dprc_witness["V-FLIP-DPRC-1/rev2-transcript@L170"], _dprc_verdict]}
	"dprc.connect": {backend: "portal", evidence: [_evidence["V-DPDMUX-4/capture-02-step-2-shared-uplink-converge@L18708"], _dprc_witness["V-FLIP-DPRC-2/rev1-transcript@L71"], _dprc_witness["V-FLIP-DPRC-2/rev1-transcript@L80"], _dprc_connect_verdict]}
	"dprc.create_cont": {backend: "portal", evidence: [_evidence["V-DPDMUX-4/capture-02-step-2-shared-uplink-converge@L12210"], _dprc_sitting, _dprc_witness["V-FLIP-DPRC-2/rev1-transcript@L62"], _dprc_witness["V-FLIP-DPRC-1/capture-lockprobe-portal@L4"], _dprc_verdict]}
	"dprc.destroy_cont": {backend: "portal", evidence: [_evidence["V-DPDMUX-4/capture-06-step-7-typed-teardown@L10332"], _dprc_witness["V-FLIP-DPRC-1/rev2-transcript@L635"], _dprc_witness["V-FLIP-DPRC-1/capture-lockprobe-portal@L1070"], _dprc_verdict]}
	"dprc.disconnect": {backend: "portal", evidence: [_evidence["V-DPSW-5/capture-04-step-3-switched-converge@L21362"], _dprc_witness["V-FLIP-DPRC-2/rev1-transcript@L77"], _dprc_connect_verdict]}
	"dprc.get_attr": {backend: "portal", evidence: [_evidence["V-DPDMUX-4/capture-02-step-2-shared-uplink-converge@L12762"], _dprc_witness["V-FLIP-DPRC-1/capture-lockprobe-portal@L426"], _dprc_verdict]}
	"dprc.get_connection": {backend: "portal", evidence: [_evidence["V-DPDMUX-4/capture-01-step-1-staging-dry-run@L1356"], _dprc_verdict]}
	"dprc.get_obj": {backend: "portal", evidence: [_evidence["V-DPDMUX-4/capture-00-selftest@L8"], _dprc_witness["V-FLIP-DPRC-1/rev2-transcript@L179"], _dprc_verdict]}
	"dprc.get_obj_count": {backend: "portal", evidence: [_evidence["V-DPDMUX-4/capture-00-selftest@L6"], _dprc_witness["V-FLIP-DPRC-1/rev2-transcript@L178"], _dprc_verdict]}
	"dprc.get_pool": {backend: "portal", evidence: [_evidence["V-DPDMUX-4/capture-01-step-1-staging-dry-run@L1022"], _dprc_verdict]}
	"dprc.get_pool_count": {backend: "portal", evidence: [_evidence["V-DPDMUX-4/capture-01-step-1-staging-dry-run@L1020"], _dprc_verdict]}
	"dprc.get_res_count": {backend: "portal", evidence: [_evidence["V-DPDMUX-4/capture-01-step-1-staging-dry-run@L1024"], _dprc_verdict]}
	"dprc.get_res_ids": {backend: "portal", evidence: _dprc_res_ids_owed}
	"dprc.open": {backend: "portal", evidence: [_evidence["V-DPDMUX-4/capture-00-selftest@L4"], _dprc_witness["V-FLIP-DPRC-1/rev2-transcript@L168"], _dprc_verdict]}
	"dprc.set_locked": {backend: "portal", evidence: [_dprc_witness["V-FLIP-DPRC-1/capture-lockprobe-portal@L642"], _dprc_lockprobe, _dprc_verdict]}
	"dprc.set_obj_label": {backend: "portal", evidence: [_evidence["V-DPSW-2/capture-01-create---label-scratch-child-dprc-as-vdpsw2@L212"], _dprc_witness["V-FLIP-DPRC-1/capture-lockprobe-portal@L218"], _dprc_lockprobe, _dprc_verdict]}
	"dprc.unassign": {backend: "portal", evidence: [_evidence["V-HARVEST-1/capture-phase-3-dprc-wiring@L72"], _dprc_witness["V-FLIP-DPRC-1/rev2-transcript@L182"], _dprc_verdict]}
	"dprtc.close": {backend: "portal", evidence: [_dprtc_observe, _dprtc_verdict]}
	"dprtc.create": {backend: "portal", evidence: [_evidence["V-TIERC-S2-1/capture-refusal-probes-portal-dprtc-create-second@L5"], _dprtc_verdict]}
	"dprtc.destroy": {backend: "portal", evidence: [_dprtc_destroy, _dprtc_verdict]}
	"dprtc.get_api_version": {backend: "portal", evidence: [_dprtc_observe, _dprtc_verdict]}
	"dprtc.get_attr": {backend: "portal", evidence: [_dprtc_observe, _dprtc_verdict]}
	"dprtc.open": {backend: "portal", evidence: [_dprtc_observe, _dprtc_verdict]}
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
