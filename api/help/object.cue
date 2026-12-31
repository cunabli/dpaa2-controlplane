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
	// Why an object identity is refused, for every object command.
	invalid: {
		form:          "an object is written family.N, such as dprc.1"
		family:        "{name} is not an object family; an object is written family.N, such as dprc.1"
		other_family:  "{object} is a {own}; it must be a {family}, written {family}.N"
		no_interfaces: "a {family} has no interfaces; it is written {family}.N"
		interface:     "{value} names an interface; an object is written family.N"
	}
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

// The families that share one wording for create, destroy and config, each with the article
// its one object takes.
_articles: {dpbp: "a", dpio: "an", dpcon: "a", dpmcp: "a", dpseci: "a"}

for name, article in _articles {
	let one = _families[name].one
	"object \(name)": short: "Read and change the \(_families[name].many) of the board"
	"object \(name) create": {
		short: "Create \(article) \(one) and show it as the board reports it"
		options: {
			label: short:     "The label the new \(one) carries"
			container: short: "The container to hold it, written dprc.N; root if omitted"
		}
	}
	"object \(name) destroy": {
		short: "Destroy \(article) \(one) and say whether it is still listed"
		options: object: short: "The \(one) to destroy, written \(name).N"
	}
	"object \(name) config": {
		short: "Set the label of \(article) \(one)"
		options: {
			object: short: "The \(one) to change, written \(name).N"
			label: short:  "The label the \(one) carries"
		}
	}
}

// Why a priority count is refused.
_priorities: {
	short: "The number of priority levels, 1 to 8"
	invalid: range: "{value} is outside 1 to {high}"
}

"object dpio create": options: {
	"num-priorities": _priorities & {
		long: """
			8 when omitted. The board does not report it back, so the answer
			shows it as unknown.
			"""
	}
	"channel-mode": {
		short: "The channel mode, local-channel or no-channel"
		long: """
			local-channel when omitted. The board does not report it back, so
			the answer shows it as unknown.
			"""
	}
}
"object dpcon create": options: "num-priorities": _priorities & {
	long: """
		2 when omitted. The board does not report it back, so the answer
		shows it as unknown.
		"""
}
"object dpmcp destroy": long: """
	The firmware does not return a destroyed command portal to its pool
	until the board reboots.
	"""

"object dpseci create": {
	invalid: count: "--num-queues says {queues} and --tx-priorities lists {given}; give one priority per queue"
	options: {
		"num-queues": {
			short: "The number of queues, 1 to 16, the same for sending and receiving"
			invalid: range: "{value} is outside 1 to {high}"
		}
		"tx-priorities": {
			short: "One priority per queue, 1 to 8, as a comma-separated list"
			invalid: range: "{value} is outside 1 to {high}"
		}
		options: {
			short: "The options of the crypto interface, as a comma-separated list"
			long: """
				Each option is written as the show report prints it. None when omitted.

				  has_cg      0x20  Congestion groups are supported
				  has_opr     0x40  Order restoration is supported
				  opr_shared  0x80  Order records are shared
				"""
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

"object dpni": short: "Read and change the network interfaces of the board"
// Why a create number is refused; 0 is always taken.
_outside: "{value} is outside 1 to {high}; 0 leaves it to the firmware"

"object dpni create": {
	short: "Create an interface and show it as the board reports it"
	long: """
		Without --container, the interface is created in the root container
		and left unplugged. With --container, it is created plugged in that
		container, and the board reports no attributes of an interface
		outside the root.
		"""
	options: {
		label: short:     "The label the new interface carries"
		container: short: "The container to hold it, written dprc.N; root if omitted"
		options: {
			short: "The options of the interface, as a comma-separated list"
			long: """
				Each option is written as the show report prints it. None when omitted.

				  single_sender      0x100       One sender for all traffic classes
				  custom_cg          0x200       --num-cgs sets the congestion groups
				  has_key_masking    0x10        Masked matches in the lookup tables
				  has_opr            0x40        Order restoration is supported
				  opr_per_tc         0x80        Order records are shared per class
				  tx_frm_release     0x1         Sent frames are freed, not confirmed
				  has_policing       0x4         Policers for each traffic class
				  shared_congestion  0x8         One congestion group for all classes
				  no_mac_filter      0x2         Only the primary MAC is accepted
				  stashing_dis       0x2000      Frame data stashing is off
				  0x80000000         0x80000000  Raw bit, kept as given
				  0x4000             0x4000      Raw bit, cleared by the firmware
				"""
		}
		"num-queues": {
			short: "The number of queues of each traffic class"
			long:  "The firmware chooses when omitted."
			invalid: range: _outside
		}
		"num-tcs": {
			short: "The number of traffic classes"
			long:  "The firmware chooses when omitted."
			invalid: range: _outside
		}
		"mac-filter-entries": {
			short: "The number of entries of the MAC address filter"
			long:  "The firmware chooses when omitted."
			invalid: range: _outside
		}
		"vlan-filter-entries": {
			short: "The number of entries of the VLAN filter"
			long:  "The firmware chooses when omitted."
			invalid: range: _outside
		}
		"qos-entries": {
			short: "The number of entries of the quality of service table"
			long:  "The firmware chooses when omitted."
			invalid: range: _outside
		}
		"fs-entries": {
			short: "The number of entries of the flow steering table"
			long:  "The firmware chooses when omitted."
			invalid: range: _outside
		}
		"num-cgs": {
			short: "The number of congestion groups"
			long:  "The firmware chooses when omitted."
			invalid: range: _outside
		}
		"dist-key-size": {
			short: "The size of the key that spreads traffic across queues"
			long: """
				The firmware chooses when omitted. The board does not report it
				back, so the answer shows it as unknown.
				"""
			invalid: range: _outside
		}
		"num-ceetm-ch": {
			short: "The number of transmit scheduling channels"
			long:  "The firmware chooses when omitted."
			invalid: range: _outside
		}
		"num-opr": {
			short: "The number of order restoration points"
			long:  "The firmware chooses when omitted."
			invalid: range: _outside
		}
	}
}
"object dpni destroy": {
	short: "Destroy an interface and say whether it is still listed"
	options: object: short: "The network interface to destroy, written dpni.N"
}
"object dpni connect": {
	short: "Connect a network interface to a port or another interface"
	long:  "An interface that is not plugged is plugged first, where it is held."
	// Why a peer is refused.
	invalid: {
		family:    "{object} is a {own}; a network interface connects to a dpmac or to another dpni"
		interface: "{value} is an interface; connect it from its own family: object {family} connect {value} dpni.N"
	}
	options: {
		object: short: "The network interface to connect, written dpni.N"
		peer: short:   "What to connect it to, written dpmac.N or dpni.N"
		plug: {
			short: "Whether to plug the interfaces before connecting them"
			long:  "True when omitted."
		}
	}
}
"object dpni disconnect": {
	short: "Break the connection a network interface holds"
	options: object: short: "The network interface to disconnect, written dpni.N"
}
"object dpni config": {
	short: "Set the label or the MAC of a network interface"
	long: """
		Give --label, --mac or both. The board reports no MAC of an interface
		outside the root container, so the answer shows it as unknown.
		"""
	options: {
		object: short: "The network interface to change, written dpni.N"
		label: short:  "The label the interface carries"
		mac: {
			short: "The primary MAC address, written 00:00:5e:00:53:07"
			invalid: mac: "{value} is not a MAC address; write six hex pairs, as 00:00:5e:00:53:07"
		}
	}
}
"object dpni bind": {
	short: "Hand a network interface to the kernel driver"
	long: """
		The kernel usually takes a plugged interface by itself. The answer
		shows the driver that holds it.
		"""
	options: object: short: "The network interface to bind, written dpni.N"
}
"object dpni unbind": {
	short: "Take a network interface from the kernel driver"
	options: object: short: "The network interface to unbind, written dpni.N"
}
