// The documents the intent commands print.
package output

// Whether the intent file parses and validates on its own.
#IntentValidity: {
	kind:           "intent_validity"
	schema_version: 1
	// The path of the file, as given.
	file:  string
	valid: bool
}

// What applying the intent would change; nothing is changed.
#Plan: {
	#PlanFields
	kind:           "plan"
	schema_version: 1
}

// The fields of a plan, which `systemd service plan` also prints.
#PlanFields: {
	// The worst class the plan's passes judge.
	headline: worst: #Class
	// The invocation's backend selection.
	backend: "auto" | "restool"
	// The selected mid-run failure policy.
	on_failure: "rollback" | "abort"
	changes: [...#Change]
	// Each construct a pass refuses to act on.
	refused: [...#Refused]
	// The budgets the run draws on, judged on this run's draw.
	admission: {
		verdict: "admitted" | "refused"
		budgets: [...#Budget]
	}
	// Each family whose board ceiling is unknown, with all the intent needs of it.
	ceilings: [...{family: string, needed: int & >=0, ceiling: null}]
	// Each tenant's container and what the run does to it.
	containers: [...#ContainerChange]
	// Each container no tenant declares and what the run does with it.
	prune: [...#Undeclared]
	// Values the intent asserts that the board does not hold; never written.
	assertions: [...#Assertion]
	objects: [...#PlannedObject]
	// The derived objects no pass of the plan previews, by family.
	not_previewed: [...{family: string, count: int & >0}]
	// Each construct a pass leaves as it is, or cannot judge this run.
	unchanged: [...#Unchanged]
	// The backend each family's commands take this run.
	routes: [...#Route]
	// What each pool holds against what the plan requires of it.
	census: [...#Census]
	warnings: [...#CompileWarning]
	// Create-time attributes of a dpni that differ from the intent; never changed.
	drift: [...#Drift]
}

// A create-time attribute of a dpni that differs from the intent, in the library's words.
#Drift: {
	object:    #ObjectName
	attribute: string
	detail:    string
}

// One assert-mode mismatch: the declared value against the one read back.
#Assertion: {
	port:     string
	field:    string
	asserted: #Mac | null
	observed: #Mac | null
	// The library's own wording of the mismatch.
	detail: string
}

#Mac: =~"^[0-9a-f]{2}(:[0-9a-f]{2}){5}$"

// One refused construct, with the public code of the refusal and its parts.
#Refused: {
	object: #ObjectName
	code:   =~"^E[0-9]{4}$"
	reason: string
	refusal: {
		kind:          "held_link_end"
		end:           string
		observed_peer: string
		planned_peer:  string | null
	} | {
		kind:      "illegal_edge"
		interface: int & >=0
		peer:      string
	} | {
		kind:     "uplink_held"
		observed: string
	} | {
		kind: "immutable_drift"
	} | {
		kind:        "below_draw"
		family:      string
		requirement: int
		drawn:       int
	}
}

// A construct a pass leaves as it is, or cannot judge this run, and what a pending one waits on.
#Unchanged: {
	object:   #ObjectName
	state:    "converged" | "pending" | "unobservable"
	waits_on: #ObjectName | null
}

#Class: "hitless" | "boundary" | "disruptive"

// The backend one family's commands take.
#Route: {family: string, backend: "restool" | "portal"}

// One object: by family, label and interface when the run makes it, by board id and
// interface when the board holds it, by family alone for counted objects no one declares;
// the rest is null.
// A planned object carries its tenant when the data states it, else null; the others never do.
#ObjectName: {
	tenant:    null
	family:    string
	label:     null
	interface: null
	id:        null
} | {
	tenant:    null
	family:    string
	label:     null
	interface: int & >=0 | null
	id:        string
} | {
	tenant:    string | null
	family:    string
	label:     string
	interface: int & >=0 | null
	id:        null
}

// A container: its board id when it exists, and its label when it has one.
#ContainerName: {
	id:    string | null
	label: string | null
}

// One change the plan makes.
#Change: {
	class:  #Class
	action: "create" | "destroy" | "connect" | "disconnect" | "bind" | "unbind" | "config" | "plug"
	object: #ObjectName
	// How many identical objects the change acts on.
	count: int & >0
	peer:  #ObjectName | null
	in:    #ContainerName
	// The declared construct the change comes from.
	from: {
		kind:      "port" | "link" | "tenant" | "fabric" | "shared_uplink"
		construct: string
	} | null
}

// One derived object, where it lives, its settings and the declared values that sized it.
#PlannedObject: {
	tenant:    string
	container: #ContainerName
	family:    string
	label:     string
	settings:  #Settings
	inputs: [...{key: string, value: int, measured: bool}]
	// The declared rate of the port a dpni terminates, in Mb/s.
	rate_mbps: int & >0 | null
	// The count asked for and the declared extra added to it; null without an extra.
	requested: int & >=0 | null
	extra:     int & >0 | null
}

// One budget: whose it is, what the run needs, what is free, and the verdict.
#Budget: {
	scope: {
		board:     true
		container: null
	} | {
		board:     false
		container: #ContainerName
	}
	family:  string
	needed:  int & >=0
	free:    int | null
	verdict: "fits" | "refused" | "not-judged"
}

// One tenant's container; action and class are null when the run leaves it as it is.
#ContainerChange: {
	container: #ContainerName
	tenant:    string
	action:    "create" | "destroy" | "unbind" | "plug" | null
	class:     #Class | null
	// Whether a driver holds an existing container; null when it was not read or is not made yet.
	bound:  bool | null
	driver: string | null
	// How the container differs from the intent.
	divergences: [..."missing" | "label" | "options" | "placement"]
}

// One container no tenant declares.
#Undeclared: {
	container:   #ContainerName
	kind:        "candidate" | "partial-candidate" | "report-only"
	disposition: "destroy" | "kept" | "untouched"
	matched: [...#Fingerprint]
	unmatched: [...#Fingerprint]
	// How many residents its parent gains when it is destroyed; null when it is not a candidate.
	parent_gains: int & >=0 | null
}

#Fingerprint: "label" | "options" | "placement"

// What one pool holds against what the plan requires of it.
#Census: {
	container:       #ContainerName
	family:          string
	required:        int & >=0
	managed:         int & >=0
	population:      int & >=0
	prune:           int & >=0
	below_drawn:     int & >=0 | null
	reboot_required: bool
}

// The settings an object is created with, by family; empty when there is none to choose.
// Each field is required, so one shape matches; no field at all is the empty default.
#Settings: *{} | {
	num_queues!: int & >=0
	options!: [...string]
} | {
	num_ifs!:           int & >=0
	max_fdbs!:          int & >=0
	max_fdb_entries!:   int & >=0
	per_fdb_flooding!:  bool
	per_fdb_broadcast!: bool
	ctrl_if!:           bool
} | {
	method!:           string
	num_ifs!:          int & >=0
	default_if!:       int & >=0
	max_dmat_entries!: int & >=0
	max_mc_groups!:    int & >=0
}

// A note the compile attached to an accepted intent.
#CompileWarning: {
	warning: "unknown_ceiling"
	family:  string
	needed:  int
} | {
	warning: "unmeasured_combination"
	tenant:  string
	rates: [...int]
}

// What a converged run did.
#Convergence: {
	#ConvergenceFields
	kind:           "convergence"
	schema_version: 1
}

// The fields of a converged run, which `systemd service apply` also prints.
#ConvergenceFields: {
	// The invocation's backend selection.
	backend: "auto" | "restool"
	// The highest disruption class the run was allowed.
	allow: #Class
	// The selected mid-run failure policy.
	on_failure: "rollback" | "abort"
	// The time budget for the ports to converge, in seconds.
	deadline: int & >=0
	// One row per act the run recorded, in order.
	changes: [...#Act]
	// Each family whose board ceiling is unknown, with all the intent needs of it.
	ceilings: [...{family: string, needed: int & >=0, ceiling: null}]
	// Each declared port as observed after the run.
	ports: [...#Port]
	// What the prune passes found and did.
	prune: [...#Pruned]
	// Capacity above the intent's need that only a reboot clears.
	clean_on_reboot: [...{object: #ObjectName, count: int & >0, in: #ContainerName}]
	// The backend each family's commands take this run.
	routes: [...#Route]
	// The notes the compile attached to the accepted intent.
	warnings: [...#CompileWarning]
}

// A declared port: its dpni, the kernel's current name for its interface, and the command
// that renames it where the two names differ.
#Port: {
	port:        string
	object:      #ObjectName | null
	interface:   string | null
	rename_with: #RenameWith | null
}

#RenameWith: ["dpaa2ctl", "systemd", "service", "apply"]

// An undeclared object a prune pass found.
#Pruned: {
	object:      #ObjectName
	kind:        "candidate" | "partial-candidate" | "report-only"
	disposition: "destroy" | "kept" | "untouched"
}

// Whether the board matches the intent, and what a run would still change.
#IntentStatus: {
	kind:           "intent_status"
	schema_version: 1
	// The library's answer: diverged when a run would still change the board or the board
	// holds a value the intent asserts otherwise.
	status: "converged" | "diverged"
	// The invocation's backend selection.
	backend: "auto" | "restool"
	// Each declared port, its dpmac and how far its dpni has come.
	ports: [...{
		#Port
		peer:  #ObjectName
		state: "absent" | "created" | "connected" | "bound"
	}]
	// What a run would still change.
	changes: [...#Change]
	// Create-time attributes of a dpni that differ from the intent; never changed.
	drift: [...#Drift]
	// Values the intent asserts that the board does not hold; never written.
	assertions: [...#Assertion]
	// Each tenant's container whose new objects the kernel sees only after a rebind.
	pending_rebind: [...{
		container: #ContainerName
		tenant:    string
		rebind_with: ["dpaa2ctl", "intent", "apply", "--allow=disruptive"]
	}]
	// The backend each family's commands take this run.
	routes: [...#Route]
}
