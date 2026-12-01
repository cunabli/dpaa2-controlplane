// Board-interface descriptor schema: invariants hold as unification, so a
// conflicting fact fails `cue vet` before any export (ADR-0026).
package dpaa2

import (
	"list"
	"math/bits"
	"strings"
)

// The single MC firmware the portal is built for (ADR-0004 §4).
#McFwVersion: "10.39.0"

// One MC command, keyed `family.verb` (ADR-0026).
#Verb: {
	id!:      =~"^[a-z0-9]+\\.[a-z0-9_]+$"
	base!:    uint16 & <=0xfff
	version!: uint & <=0xf
	// Derived: an authored word that disagrees is a conflict.
	word:          uint16 & bits.Or(bits.Lsh(base, 4), version)
	mc_fw_version: #McFwVersion
}

// The vendor pins a fact traces to; a silicon namespace declares it once
// (ADR-0026).
#Provenance: {
	kernel!: {
		describe!:    string
		head!:        =~"^[0-9a-f]{40}$"
		uapi_commit!: =~"^[0-9a-f]{40}$"
	}
	restool!: {
		tag!:    string
		commit!: =~"^[0-9a-f]{40}$"
	}
	mc_fw_version: #McFwVersion
}

// One capture citation into the banked corpora under models/board/,
// addressed by line, by frame, or by an anchor string the cited file must
// contain (ADR-0026). The id names the suite, the capture stem, and the
// address: `<suite>/<capture-stem>@L<line>`, `@F<frame>`, or `@A<ordinal>`.
#Evidence: {
	id!:         =~"^[^/]+/[^/]+@[LFA][0-9]+$"
	file!:       string
	provenance!: #Provenance
	{line!: uint & >=1} | {frame!: uint} | {anchor!: string & !=""}
}

// ADR-0028: one known firmware or restool behavior, minted only from a
// triaged observation, so it carries at least one sighting.
#Indicator: {
	id!:       =~"^[a-z0-9][a-z0-9-]*[a-z0-9]$"
	behavior!: string & !=""
	evidence!: list.MinItems(1) & [...#Evidence]
	revisit!: string & !=""
	sightings!: list.MinItems(1) & [...#Sighting]
}

// ADR-0028: one occurrence of an indicator; the provenance pin on the
// observed witness carries the kernel and restool revision.
#Sighting: {
	observed!: #Evidence
	fw!:       #McFwVersion
}

// One `fsl_mc_accepted_cmds[]` entry (ADR-0026).
#WhitelistRow: {
	name!:            string
	value!:           uint16
	mask!:            uint16
	size!:            uint
	token!:           bool
	cap_net_admin!:   bool
	check_module_id!: bool
	provenance!:      #Provenance
	portal_backed:    bool | *false
	evidence: [...#Evidence]
	if portal_backed {
		evidence: list.MinItems(1)
	}
}

// fsl_mc_command_check for one word against one row: masked equality, and
// a CHECK_MODULE_ID row also needs the module field in 1..=0x10.
#Matches: {
	word: uint16
	row:  #WhitelistRow
	_mod: bits.And(bits.Rsh(word, 4), 0x3f)
	ok:   bits.And(word, row.mask) == row.value &&
		(!row.check_module_id || (_mod >= 1 && _mod <= 0x10))
}

// Every driven verb resolves against exactly one row. The kernel takes the
// first match; requiring a single match makes table order irrelevant.
#Resolution: {
	verbs: [string]: #Verb
	whitelist: [...#WhitelistRow]
	candidates: {
		for id, v in verbs {
			(id): [for r in whitelist if (#Matches & {word: v.word, row: r}).ok {r.name}]
		}
	}
	candidates: [string]: list.MinItems(1) & list.MaxItems(1)
}

// Every raw probe matches no row: the kernel refuses it, which is the
// behaviour the probe exists to show.
#ProbeIsolation: {
	probes: [string]: #Verb
	whitelist: [...#WhitelistRow]
	candidates: {
		for id, p in probes {
			(id): [for r in whitelist if (#Matches & {word: p.word, row: r}).ok {r.name}]
		}
	}
	candidates: [string]: list.MaxItems(0)
}

// One migration-ledger row, keyed `family.verb`: the pinned command version,
// the backend that drives the verb, and the gate evidence behind a portal
// flip. The flip is authored campaign state, never derived (ADR-0026).
#LedgerRow: {
	id!:      =~"^[a-z0-9]+\\.[a-z0-9_]+$"
	version!: uint & <=0xf
	backend!: "restool" | "portal" | "unreachable"
	evidence: [...#Evidence]
	if backend == "portal" {
		evidence: list.MinItems(1)
	}
	// The token is unmintable on this silicon: an invariant plus a witnessed
	// refusal prove it (ADR-0026). The invariant is a docs/baseline/ citation.
	if backend == "unreachable" {
		evidence: list.MinItems(2)
		_invariants: [for e in evidence if strings.HasPrefix(e.file, "docs/baseline/") {e.id}]
		_invariants: list.MinItems(1)
	}
}

// Ledger coverage both ways: a row naming no catalogued verb fails the
// version lookup, and a catalogued verb with no row surfaces as a row with
// no backend. The row's version is the catalogue's; an authored one that
// disagrees is a conflict.
#Ledger: {
	verbs: [string]: #Verb
	rows: [ID=string]: #LedgerRow & {id: ID, version: verbs[ID].version}
	rows: {for id, _ in verbs {(id): {}}}
}

// How the portal's typed refusal relates to restool's for one corpus row:
// equal, or a divergence strictly more informative than restool's
// (mc-portal-backend design D14).
#Direction: "equal" | "ambiguity-preserved" | "never-reached-the-firmware" | "typed-over-silent-success"

// A row verdict: a direction, or an undecidable busy/timeout pair the kernel
// hands one errno for either side (mc-portal-backend design D14).
#Verdict: #Direction | "kernel-or-firmware-busy" | "kernel-or-firmware-timeout"

// One errno-table row, authored: the errno a failed portal ioctl returns,
// restool's reverse guess and the stderr line it prints, and the recorded
// verdict. Citations run the three-link chain (status enum, kernel
// status-to-errno, restool errno-to-status); evidence takes harvested
// witness ids in place (mc-portal-backend design D14).
#ErrnoRow: {
	case!: =~"^[a-z0-9-]+$"
	errno!: {
		name!:   =~"^E[A-Z]+$"
		number!: uint & >=1
	}
	// restool's status guess, or "none" where its default arm returns the
	// raw error.
	restool!: {
		guess!:   (uint8 & <=0xc) | "none"
		message!: string
	}
	verdict!:   #Verdict
	rationale?: string
	provenance!: [string, ...string]
	evidence: [...#Evidence]
	// A status-to-errno mapping no tap frame witnesses yet; present, it
	// states why (tier-c-families design D6).
	unwitnessed?: rationale!: string & !=""
	// EPERM is the kernel capability gate or firmware NO_PRIVILEGE; the
	// capability the process holds settles it.
	if errno.name == "EPERM" {
		capability_held!: bool
	}
	if verdict == "kernel-or-firmware-busy" {
		errno: name: "EBUSY"
	}
	if verdict == "kernel-or-firmware-timeout" {
		errno: name: "ETIMEDOUT"
	}

	// Both candidates of an undecidable pair: the firmware status restool
	// guesses and the portal's transport reading.
	if verdict == "kernel-or-firmware-busy" || verdict == "kernel-or-firmware-timeout" {
		candidates!: {
			firmware:   restool.guess
			transport!: "busy" | "timed-out"
		}
	}
}

// One family-scoped policy row: a refusal restool and the portal handle
// differently, each side in one plain sentence (mc-portal-backend design D14).
#PolicyRow: {
	case!:    =~"^[a-z0-9-]+$"
	family!:  =~"^dp[a-z]+$"
	restool!: string
	portal!:  string
	verdict!: #Direction
	provenance!: [string, ...string]
	evidence: [...#Evidence]
}

// The error-surface corpus: the errno table plus the policy rows, case ids
// unique across both.
#ErrorSurface: {
	errno: [...#ErrnoRow]
	policy: [...#PolicyRow]
	_cases: list.Concat([[for r in errno {r.case}], [for r in policy {r.case}]])
	_cases: list.UniqueItems()
}

// The operands the tier-C creates carry, pinned once so both
// backends marshal the same bytes (tier-c-families design D8, D15). Closed:
// only the operand-bearing creates; dprtc and dpdbg take none. Domains match
// the typed shapes in dpaa2-api families/{dpci,dpdcei,dpdmai}.rs.
#CreateOperands: close({
	// fsl_dpci_cmd.h struct dpci_cmd_create num_of_priorities.
	dpci!: num_of_priorities!: uint8 & >=1 & <=2
	// fsl_dpdcei_cmd.h struct dpdcei_cmd_create engine, priority.
	dpdcei!: {
		engine!:   "compression" | "decompression"
		priority!: uint8 & >=1 & <=8
	}
	// fsl_dpdmai_cmd.h struct dpdmai_cmd_create priorities[2], num_queues.
	dpdmai!: {
		priorities!: [uint8 & >=1 & <=8, uint8 & >=1 & <=8]
		num_queues!: uint8 & >=1 & <=16
	}
})

// One refusal probe the verify harness fires (tier-c-families design D3; ruling
// R-7.1-1 on bead dpaa2-controlplane-lvt1.16): a catalogued verb the board is
// expected to refuse, with the MC status the tap must witness, or "unknown"
// for a probe whose either outcome banks. "both" legs fire the portal frame
// and the declared restool argv; "portal-only" names a verb restool cannot
// put on the wire. A definition, so closed: an undeclared field refuses
// (close() would refuse the conditional restool field too).
#RefusalProbe: {
	id!:     =~"^[a-z0-9][a-z0-9-]*[a-z0-9]$"
	family!: =~"^dp[a-z]+$"
	verb!:   or([for k, _ in verbs {k}])
	// The catalogue word the tap referee matches the probe's frame by.
	word: verbs[verb].word
	operands!: close({
		aiop_id?:           uint32
		aiop_container_id?: uint32
		object_id?:         uint32
	})
	legs!:     "both" | "portal-only"
	expected!: =~"^0x[0-9a-f]{1,2}$" | "unknown"
	evidence!: list.MinItems(1) & [...#Evidence]
	if legs == "both" {
		restool!: ["restool", ...string]
	}
}

// One restool invocation the adapter, model driver, or suite harness
// renders, traced call by call to the MC command it emits (ADR-0026).
#Invocation: {
	key!:   string
	table!: "adapter" | "harness"
	calls!: [...{flib!: string, verb!: string}]
	note!:  string
	claim!: "verified" | "read"
}

// An invocation whose every call names a catalogued verb.
#CataloguedInvocation: #Invocation & {calls: [...{verb: or([for k, _ in verbs {k}])}]}

// A frozen conformance trace (ADR-0025 §4): journal-born evidence kept on
// the data side as JSON under lx2160a/conformance/ (ADR-0026). This schema
// and the DTOs in crates/dpaa2-verify/src/intent/promotion.rs are two
// renderings of one shape; the shared refusal fixtures and the pinned
// kitchen-sink file under conformance/_fixtures/ catch drift. Generating one
// from the other waits for a third consumer or for fixture sync to become a
// tax. Optional fields mirror serde reading an absent Option as None.
#PromotedTrace: {
	schema!:     "dpaa2-verify/promoted-trace/v1"
	name!:       string
	provenance!: #TraceProvenance
	init!: [...{
		obj!:         #TraceObj
		parent?:      #TraceObj | null
		plugged!:     bool
		bus_visible!: bool
		bind!:        "Unbound" | "Kernel" | "Vfio"
		link_up!:     bool
	}]
	edges!: [...[#TraceEndpoint, #TraceEndpoint]]
	journal!: [...{
		record!: #TraceRecord
		attempts!: [...{
			seq!:     uint64
			command!: #TraceFrame
			outcome!: {Answered!: #TraceFrame} | {Refused!: {errno!: int32}}
			family!:     string
			verb!:       string
			provenance!: #TraceProvenance
		}]
	}]
	verdict!: {
		lifecycle!: [...#TraceStep]
		orchestration!: [...#TraceStep]
	}
}

#TraceProvenance: "observed-live" | "observed-fake" | "decoded-corpus" | "synthetic"

#TraceFamily: "Dprc" | "Dpni" | "Dpmac" | "Dpbp" | "Dpio" | "Dpcon" | "Dpmcp" | "Dpseci" |
	"Dpsw" | "Dpdmux" | "Dpaiop" | "Dpci" | "Dpdcei" | "Dpdmai" | "Dprtc" | "Dpdbg"

#TraceObj: {fam!: #TraceFamily, num!: uint32}

#TraceEndpoint: {obj!: #TraceObj, port!: uint32}

// One 64-byte MC frame as hex; the parser reads either case.
#TraceFrame: =~"^[0-9a-fA-F]{128}$"

// One actuation record, ids as raw numbers.
#TraceRecord: {DpniCreated!: {dpni!: uint32, container?: uint32 | null}} |
	{DprcCreated!: {dprc!: uint32}} |
	{PoolObjectCreated!: {object!: #TraceObj, container?: uint32 | null}} |
	{DpseciCreated!: {object!: #TraceObj, container?: uint32 | null}} |
	{DpswCreated!: {object!: #TraceObj, container?: uint32 | null}} |
	{DpdmuxCreated!: {object!: #TraceObj, container?: uint32 | null}} |
	{Connected!: {ancestor!: uint32, dpni!: uint32, peer!: #TraceObj}} |
	{SwitchPortConnected!: {ancestor!: uint32, dpsw!: #TraceObj, ifx!: uint32, peer!: #TraceObj}} |
	{DpniBound!: {dpni!: uint32}} |
	{DprcBound!: {dprc!: uint32}}

#TraceStep: {index!: uint64, action!: string, unknowns!: [...string]}

// The platform catalogue: the driven verbs, the raw probes no restool verb
// emits (kept out of #Resolution; #ProbeIsolation holds that they match no
// row), and the invocations, each call naming a catalogued verb (ADR-0026).
verbs: [ID=string]: #Verb & {id: ID}
probes: [ID=string]: #Verb & {id: ID}
invocations: [...#CataloguedInvocation]
