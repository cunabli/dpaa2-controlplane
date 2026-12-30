// The object commands: one family per subcommand, its verbs below it.
package help

// Each family by its firmware name: what its objects are called; a family with a show verb
// also names one object.
_families: {
	dprc: {one: "container", many: "containers"}
	dpni: {one: "network interface", many: "network interfaces"}
	dpmac: {one: "MAC port", many: "MAC ports"}
	dpbp: {one: "buffer pool", many: "buffer pools"}
	dpio: {one: "I/O portal", many: "I/O portals"}
	dpcon: {one: "concentrator", many: "concentrators"}
	dpmcp: {one: "command portal", many: "command portals"}
	dpseci: {one: "crypto interface", many: "crypto interfaces"}
	dpsw: {one: "switch", many: "switches"}
	dpdmux: {one: "demultiplexer", many: "demultiplexers"}
	dpaiop: {many: "AIOP containers"}
	dpci: {one: "communication interface", many: "communication interfaces"}
	dpdcei: {one: "compression engine", many: "compression engines"}
	dpdmai: {one: "DMA interface", many: "DMA interfaces"}
	dprtc: {one: "real-time clock", many: "real-time clocks"}
	dpdbg: {many: "debug objects"}
}

object: {
	short: "Act on one Management Complex object directly"
	long: """
		These commands act on the board directly, outside the declared
		intent; a later intent apply may undo them or meet state it cannot
		converge from.
		"""
}

// A family whose objects the commands also change says so in its own entry below.
for name, family in _families {
	"object \(name)": short: *"Read the \(family.many) of the board" | #Short
	"object \(name) list": {
		short: "List the \(family.many) a container holds"
		options: container: short: "The container to list, written dprc.N; the root if omitted"
	}
	if family.one != _|_ {
		"object \(name) show": {
			short: "Show one \(family.one) as the board reports it"
			options: object: short: "The \(family.one) to show, written \(name).N"
		}
	}
}

"object dprc": short: "Read and change the containers of the board"
"object dprc create": {
	short: "Create a container and show it as the board reports it"
	options: {
		container: short: "The parent container, written dprc.N; the root if omitted"
		label: short:     "The label the new container carries"
		spawn: {
			short: "Whether the container may create containers of its own"
			long:  "True when omitted."
		}
		alloc: {
			short: "Whether the container may draw resources for its objects"
			long:  "True when omitted."
		}
		"obj-create": {
			short: "Whether objects may be created inside the container"
			long:  "True when omitted."
		}
		"topology-changes": {
			short: "Whether the container may connect and disconnect objects"
			long:  "False when omitted."
		}
	}
}
"object dprc destroy": {
	short: "Destroy a container and say whether it is still listed"
	options: object: short: "The container to destroy, written dprc.N"
}
"object dprc assign": {
	short: "Move an object into a container, plug it, or both"
	long: """
		Give --to, --plugged or both. The object may be of any family, and
		the answer is its own report as the board holds it afterwards.
		"""
	options: {
		object: short:  "The object to assign, written family.N"
		to: short:      "The container to move it into, written dprc.N"
		plugged: short: "Whether the object is plugged where it ends up"
	}
}
"object dprc unassign": {
	short: "Return an object from a container to the root"
	long:  "The answer is the object's own report as the board holds it afterwards."
	options: {
		object: short: "The object to return, written family.N"
		from: short:   "The container that holds it, written dprc.N"
	}
}
"object dprc config": {
	short: "Set the label or the lock of a container"
	long:  "Give --label, --locked or both."
	options: {
		object: short: "The container to change, written dprc.N"
		label: short:  "The label the container carries"
		locked: {
			short: "Whether the container is locked"
			long:  "The board does not report the lock back, so the answer shows it as unknown."
		}
	}
}
"object dprc bind": {
	short: "Hand a container to a driver"
	long: """
		With kernel, the kernel's own container driver takes it. With vfio,
		the container goes to VFIO for a program in user space: the tool
		sets the driver override, then binds, and a failure between the two
		leaves the override set.
		"""
	options: {
		object: short: "The container to bind, written dprc.N"
		driver: short: "The driver to hand the container to"
	}
}
"object dprc unbind": {
	short: "Take a container from its driver"
	long:  "A container bound to VFIO also loses its driver override."
	options: object: short: "The container to unbind, written dprc.N"
}
