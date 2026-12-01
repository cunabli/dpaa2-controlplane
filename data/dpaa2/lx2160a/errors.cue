// Authored error-surface corpus: the errno table total over the portal
// judgment's errnos plus the family policy rows. Edit by hand; a provoked
// refusal upgrades a row's evidence in place (mc-portal-backend design D14).
package lx2160a

import "cunabli.dev/dpaa2/dpaa2"

// restool's stderr line is ERROR_PRINTF("MC error: %s (status %#x)\n").
_chain: [
	"restool d9fbfc6 mc_v10/fsl_mc_cmd.h:82-93 (enum mc_cmd_status)",
	"linux lf-6.6.52-2.2.0-34-gfcd6a9d468fb drivers/bus/fsl-mc/mc-sys.c:46-66 (status-to-errno table), mc-sys.c:275-285 (mc_send_command)",
	"restool d9fbfc6 restool.c:298-326 (flib_error_to_mc_status)",
	"restool d9fbfc6 restool.c:332-353 (mc_status_to_string), common/utils.h:50-57 (ERROR_PRINTF)",
]
// The default arm hands back the raw error, which mc_status_to_string reads
// as out of table.
_no_guess: [for c in _chain {c}, "restool d9fbfc6 restool.c:328-329 (default arm returns the raw error)"]
_fence: "no MC status converts to this errno, so the kernel refused before the firmware saw the command"

// The V-FLIP-DPSW-1 rev1 dead-open probe: the portal's dpsw.open of the
// destroyed id 0 came back ENAVAIL with the buffer echoed, no status copied
// back, so the firmware answered NO_RESOURCE (0x8). restool refused the same
// open client-side, so only the portal leg reached the firmware.
_deadopen_capture: dpaa2.#Evidence & {
	id:         "V-FLIP-DPSW-1/capture-deadopen-portal@L3"
	file:       "models/board/V-FLIP-DPSW-1/corpus/capture-deadopen-portal.mc"
	line:       3
	provenance: _pin
}

// The same sitting's candidate-leg dead-open transcript line.
_deadopen_sitting: dpaa2.#Evidence & {
	id:         "V-FLIP-DPSW-1/rev1-transcript@L55"
	file:       "models/board/V-FLIP-DPSW-1/verdicts/rev1-transcript.jsonl"
	line:       55
	provenance: _pin
}

// The V-TIERC-S2-1 rev1 dpaiop create on LX2160, which has no AIOP: the RSP
// carries the firmware-written 0x6 under ENXIO on both legs, and restool
// printed "Configuration error (status 0x6)".
_enxio_create_portal: dpaa2.#Evidence & {
	id:         "V-TIERC-S2-1/capture-refusal-probes-portal-dpaiop-create@L5"
	file:       "models/board/V-TIERC-S2-1/corpus/capture-refusal-probes-portal-dpaiop-create.mc"
	line:       5
	provenance: _pin
}

_enxio_create_restool: dpaa2.#Evidence & {
	id:         "V-TIERC-S2-1/capture-refusal-probes-restool-dpaiop-create@L7"
	file:       "models/board/V-TIERC-S2-1/corpus/capture-refusal-probes-restool-dpaiop-create.mc"
	line:       7
	provenance: _pin
}

// The same sitting's portal open of the never-created dpaiop.0: 0x6 under
// ENXIO, unlike the 0x8 dead open of a destroyed id.
_enxio_open_absent: dpaa2.#Evidence & {
	id:         "V-TIERC-S2-1/capture-refusal-probes-portal-dpaiop-open-absent@L3"
	file:       "models/board/V-TIERC-S2-1/corpus/capture-refusal-probes-portal-dpaiop-open-absent.mc"
	line:       3
	provenance: _pin
}

error_surface: dpaa2.#ErrorSurface & {
	errno: [
		{case: "eacces", errno: {name: "EACCES", number: 13}, restool: {guess: 0x3, message: "MC error: Authentication error (status 0x3)"}, verdict: "equal", provenance: _chain},
		{case: "eperm-capability-held", errno: {name: "EPERM", number: 1}, capability_held: true, restool: {guess: 0x4, message: "MC error: No privilege (status 0x4)"}, verdict: "equal", provenance: _chain},
		{case: "eperm-capability-missing", errno: {name: "EPERM", number: 1}, capability_held: false, restool: {guess: 0x4, message: "MC error: No privilege (status 0x4)"}, verdict: "never-reached-the-firmware"
			rationale:  "the portal's capability preflight refuses unsent; restool sends and blames NO_PRIVILEGE for the kernel capability gate"
			provenance: _chain
		},
		{case: "ebusy", errno: {name: "EBUSY", number: 16}, restool: {guess: 0xa, message: "MC error: Device is busy (status 0xa)"}, verdict: "kernel-or-firmware-busy", candidates: transport: "busy", provenance: _chain},
		{case: "etimedout", errno: {name: "ETIMEDOUT", number: 110}, restool: {guess: 0x7, message: "MC error: Operation timed out (status 0x7)"}, verdict: "kernel-or-firmware-timeout", candidates: transport: "timed-out", provenance: _chain},
		{case: "eio", errno: {name: "EIO", number: 5}, restool: {guess: 0x5, message: "MC error: DMA or I/O error (status 0x5)"}, verdict: "ambiguity-preserved", provenance: _chain},
		{case: "enxio", errno: {name: "ENXIO", number: 6}, restool: {guess: 0x6, message: "MC error: Configuration error (status 0x6)"}, verdict: "ambiguity-preserved", provenance: _chain
			evidence: [_enxio_create_portal, _enxio_create_restool, _enxio_open_absent]
		},
		{case: "enavail", errno: {name: "ENAVAIL", number: 119}, restool: {guess: 0x8, message: "MC error: No resources (status 0x8)"}, verdict: "ambiguity-preserved", provenance: _chain
			evidence: [_deadopen_capture, _deadopen_sitting]
		},
		{case: "enomem", errno: {name: "ENOMEM", number: 12}, restool: {guess: 0x9, message: "MC error: No memory available (status 0x9)"}, verdict: "ambiguity-preserved", provenance: _chain},
		{case: "enotsupp", errno: {name: "ENOTSUPP", number: 524}, restool: {guess: 0xb, message: "MC error: Unsupported operation (status 0xb)"}, verdict: "ambiguity-preserved", provenance: _chain},
		{case: "enodev", errno: {name: "ENODEV", number: 19}, restool: {guess: 0xc, message: "MC error: Invalid state (status 0xc)"}, verdict: "ambiguity-preserved", provenance: _chain},
		{case: "enoent", errno: {name: "ENOENT", number: 2}, restool: {guess: "none", message: "MC error: Unknown MC error (status 0xfffffffe)"}, verdict: "never-reached-the-firmware", rationale: _fence, provenance: _no_guess},
		{case: "ebadf", errno: {name: "EBADF", number: 9}, restool: {guess: "none", message: "MC error: Unknown MC error (status 0xfffffff7)"}, verdict: "never-reached-the-firmware", rationale: _fence, provenance: _no_guess},
		{case: "efault", errno: {name: "EFAULT", number: 14}, restool: {guess: "none", message: "MC error: Unknown MC error (status 0xfffffff2)"}, verdict: "never-reached-the-firmware", rationale: _fence, provenance: _no_guess},
		{case: "enotty", errno: {name: "ENOTTY", number: 25}, restool: {guess: "none", message: "MC error: Unknown MC error (status 0xffffffe7)"}, verdict: "never-reached-the-firmware", rationale: _fence, provenance: _no_guess},
		// Stands for every errno judge() does not name; EINVAL is the kernel's
		// answer to an out-of-table MC status.
		{case: "default-arm", errno: {name: "EINVAL", number: 22}, restool: {guess: "none", message: "MC error: Unknown MC error (status 0xffffffea)"}, verdict: "ambiguity-preserved"
			rationale:  "restool reports an MC error; the portal keeps an out-of-table status and a kernel refusal as candidates"
			provenance: _no_guess
		},
	]
	policy: [
		{case: "dpni-no-mac-filter", family: "dpni"
			restool: "restool prints that DPNI_OPT_NO_MAC_FILTER forbids the MAC, skips the set, and exits 0."
			portal:  "the portal refuses set_mac with a typed refusal and sends no frame."
			verdict: "typed-over-silent-success"
			provenance: ["restool d9fbfc6 dpni_commands.c:2031-2041 (the NO_MAC_FILTER pre-read jumps to close with error 0)"]
		},
		{case: "dpmac-counter-refusal", family: "dpmac"
			restool: "restool prints the refused counter's MC error, stops listing counters, and exits 0, so the shim reads the short list as a version signal."
			portal:  "the portal types the refused counter and fails the whole observe_dpmac."
			verdict: "typed-over-silent-success"
			provenance: ["restool d9fbfc6 dpmac_commands.c:311-331 (print_dpmac_counters returns on the first refusal)", "restool d9fbfc6 dpmac_commands.c:480-482 (the return value is dropped and error reset to 0)"]
		},
	]
}
