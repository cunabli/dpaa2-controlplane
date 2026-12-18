// The documents the systemd commands print.
package output

// The plan `intent plan` prints, then what the host step would do; nothing is changed.
#ServicePlan: {
	#PlanFields
	kind:           "service_plan"
	schema_version: 1
	// One row per link file the host step would write.
	host: [...#PlannedName]
}

// A link file the host step would write and the rename it would trigger. A value that
// exists only once the board converges, or that cannot be read, is null.
#PlannedName: {
	port: string
	// The port's dpni; null while it is not made yet.
	object: #ObjectName | null
	file:   string
	// The MAC the file matches.
	mac: #Mac | null
	// The kernel's current name for the port's interface.
	interface: string | null
	// The declared name, when the current one differs.
	rename_to: string | null
}

// What a converged run did, then what the host step did.
#ServiceConvergence: {
	#ConvergenceFields
	kind:           "service_convergence"
	schema_version: 1
	// One row per port the host step considered.
	host: [...#AppliedName]
}

// A port the host step considered.
#AppliedName: {
	port: string
	// The link file written; null when none was.
	file: string | null
	// The MAC the file matches.
	mac: #Mac | null
	// The name udev was asked to rename the interface from; null when no rename was asked.
	renamed_from: string | null
	// The kernel's name for the interface, read after the host step.
	interface: string | null
}
