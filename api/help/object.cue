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
	dpdmux: {one: "demux", many: "demuxes"}
	dpaiop: {many: "AIOP containers"}
	dpci: {one: "communication interface", many: "communication interfaces"}
	dpdcei: {one: "compression engine", many: "compression engines"}
	dpdmai: {one: "DMA interface", many: "DMA interfaces"}
	dprtc: {one: "real-time clock", many: "real-time clocks"}
	dpdbg: {one: "debug object", many: "debug objects"}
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
_articles: {dpbp: "a", dpio: "an", dpcon: "a", dpmcp: "a", dpseci: "a", dpsw: "a", dpdmux: "a", dpci: "a", dpdcei: "a", dpdmai: "a", dprtc: "a", dpdbg: "a"}

for name, article in _articles {
	let one = _families[name].one
	"object \(name)": short: "Read and change the \(_families[name].many) of the board"
	"object \(name) create": {
		short: *"Create \(article) \(one) and show it as the board reports it" | #Short
		options: {
			label: short: "The label the new \(one) carries"
			// A dpdbg is created in the root container only.
			if name != "dpdbg" {
				container: short: "The container to hold it, written dprc.N; root if omitted"
			}
		}
	}
	"object \(name) destroy": {
		short: *"Destroy \(article) \(one) and say whether it is still listed" | #Short
		options: object: short: "The \(one) to destroy, written \(name).N"
	}
}

// The families whose config sets only the label share its wording; dpmac is never created.
for name, article in {_articles, dpmac: "a"} {
	let one = _families[name].one
	"object \(name) config": {
		short: "Set the label of \(article) \(one)"
		options: {
			object: short: "The \(one) to change, written \(name).N"
			label: short:  "The label the \(one) carries"
		}
	}
}

// The families created plugged unless --plug false is given.
for name in ["dpdcei", "dpdmai", "dprtc", "dpdbg"] {
	"object \(name) create": options: plug: short: "Whether to plug the new \(_families[name].one); true if omitted"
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
// Why a peer written as an interface is refused, for every connect.
_peer_interface: "{value} is an interface; connect it from its own family: object {family} connect {value} dpni.N"

// Whether a connect plugs first, for every connect.
_plug: {
	short: "Whether to plug the interfaces before connecting them"
	long:  "True when omitted."
}

"object dpni connect": {
	short: "Connect a network interface to a port or another interface"
	long:  "An interface that is not plugged is plugged first, where it is held."
	// Why a peer is refused.
	invalid: {
		family:    "{object} is a {own}; a network interface connects to a dpmac or to another dpni"
		interface: _peer_interface
	}
	options: {
		object: short: "The network interface to connect, written dpni.N"
		peer: short:   "What to connect it to, written dpmac.N or dpni.N"
		plug: _plug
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

// The families whose objects have interfaces, each with the word its object takes.
_interfaces: {dpsw: "switch", dpdmux: "demux"}

for name, word in _interfaces {
	// Why an interface of the family is refused.
	let refused = {
		family: "{object} is a {own}; write a \(word) interface as \(name).N.I"
		index:  "{value} names no interface; write a \(word) interface as \(name).N.I"
	}
	"object \(name) connect": {
		// Why a peer is refused.
		invalid: {
			family:    "{object} is a {own}; a \(word) interface connects to a dpni or to a dpmac"
			interface: _peer_interface
		}
		options: {
			interface: invalid: refused
			peer: short:        "What to connect it to, written dpni.N or dpmac.N"
			plug: _plug
		}
	}
	"object \(name) disconnect": options: interface: invalid: refused
}

// The families whose unbind takes the object from any driver, each with the word its object
// takes.
for name, word in {_interfaces, dprtc: "real-time clock"} {
	"object \(name) unbind": {
		short: "Take a \(word) from the driver that holds it"
		long:  *"A \(word) bound to a driver cannot be destroyed; unbind it first." | string
		options: object: short: "The \(word) to unbind, written \(name).N"
	}
}

// Why a switch or a demux create number is refused; 0 is in range.
_from_zero: "{value} is outside 0 to {high}"

// Why a switch or a demux create number is refused; 0 is not in range.
_from_one: "{value} is outside 1 to {high}"

"object dpsw create": {
	long: """
		The switch is created unplugged. Connect its interfaces, then plug it
		with object dprc assign; the kernel driver takes a plugged switch.
		"""
	invalid: tables: "--max-fdbs says {tables} and --num-ifs says {interfaces}; give one forwarding table per interface or more"
	options: {
		"num-ifs": {
			short: "The number of interfaces of the switch, 1 to 255"
			invalid: range: _from_one
		}
		options: {
			short: "The options of the switch, as a comma-separated list"
			long: """
				Each option is written as the show report prints it. None when omitted.

				  flooding_dis           0x1    Flooding is disabled
				  multicast_dis          0x4    Multicast is disabled
				  flooding_metering_dis  0x20   Flooding is not metered
				  metering_en            0x40   Metering is enabled
				  bp_per_if              0x80   One buffer pool per interface
				  lag_dis                0x100  Link aggregation is disabled
				"""
		}
		"max-vlans": {
			short: "The number of VLANs the switch can hold, up to 65535"
			long:  "16 when omitted."
			invalid: range: _from_zero
		}
		"max-fdbs": {
			short: "The number of forwarding tables, from --num-ifs up to 255"
			long:  "The same as --num-ifs when omitted."
			invalid: range: _from_zero
		}
		"max-fdb-entries": {
			short: "The number of forwarding entries, up to 65535"
			long:  "1024 when omitted."
			invalid: range: _from_zero
		}
		"fdb-aging-time": {
			short: "The seconds a learned address is kept, up to 65535"
			long:  "300 when omitted."
			invalid: range: _from_zero
		}
		"max-fdb-mc-groups": {
			short: "The number of multicast groups, up to 65535"
			long:  "32 when omitted."
			invalid: range: _from_zero
		}
		"component-type": {
			short: "The VLAN component type, c-vlan or s-vlan"
			long:  "c-vlan when omitted."
		}
	}
}
"object dpsw connect": {
	short: "Connect a switch interface to a network interface or a port"
	long: """
		A network interface that is not plugged is plugged first, where it
		is held. The switch itself is not plugged.
		"""
	options: interface: short: "The switch interface to connect, written dpsw.N.I"
}
"object dpsw disconnect": {
	short: "Break the connection a switch interface holds"
	options: interface: short: "The switch interface to disconnect, written dpsw.N.I"
}

"object dpdmux create": {
	long: """
		The demux is created unplugged. Connect its interfaces, then plug it
		with object dprc assign; the kernel driver takes a plugged demux and
		draws one dpmcp from its container.
		"""
	invalid: default: "--default-if says {default} and --num-ifs says {downlinks}; the default interface is 0 or one of the downlinks"
	options: {
		method: short: "How frames are steered to a downlink"
		"num-ifs": {
			short: "The number of downlink interfaces, 1 to 65535"
			long:  "The uplink is interface 0 and is not counted."
			invalid: range: _from_one
		}
		"default-if": {
			short: "The default interface of the demux, 0 to --num-ifs"
			long:  "0 when omitted."
			invalid: range: _from_zero
		}
		"max-dmat-entries": {
			short: "The size of the address table, 1 to 65535"
			long: """
				64 when omitted. Where the board does not report it, the answer
				shows unknown.
				"""
			invalid: range: _from_one
		}
		"max-mc-groups": {
			short: "The number of multicast groups, 1 to 65535"
			long: """
				32 when omitted. Where the board does not report it, the answer
				shows unknown.
				"""
			invalid: range: _from_one
		}
	}
}
"object dpdmux connect": {
	short: "Connect a demux interface to a port or a network interface"
	long: """
		Interface 0 is the uplink and takes a dpmac. The others are downlinks
		and take a dpni; that connection cannot be broken afterwards, only
		removed by destroying the dpni or the demux. A network interface that
		is not plugged is plugged first, where it is held.
		"""
	invalid: pair: "interface 0 of a demux takes only a dpmac and the others only a dpni; asked for: {interface} and {peer}"
	options: interface: short: "The demux interface to connect, written dpdmux.N.I"
}
"object dpdmux disconnect": {
	short: "Break the connection a demux interface holds"
	long:  "Only the uplink's connection to a dpmac can be broken."
	options: interface: short: "The demux interface to disconnect, written dpdmux.N.I"
}

"object dpaiop": long: """
	The firmware of this board refuses to create an AIOP container, so
	the family has no other command.
	"""

"object dpmac": short: "Read and label the MAC ports of the board"

"object dpci create": {
	short: "Create a communication interface and show what the board reports"
	long:  "The communication interface is created unplugged; its connect plugs it."
	options: "num-priorities": {
		short: "The number of priority levels, 1 to 2"
		invalid: range: _from_one
	}
}
"object dpci destroy": short: "Destroy a communication interface and say if it is still listed"
"object dpci connect": {
	short: "Connect two communication interfaces"
	long: """
		An interface that is not plugged is plugged first, where it is held.
		The link stays down until a consumer enables it.
		"""
	// Why one interface named twice is refused.
	invalid: same: "{object} cannot be connected to itself; name another communication interface"
	options: {
		object: short: "The communication interface to connect, written dpci.N"
		other: short:  "The other end, written dpci.N"
		plug: _plug
	}
}
"object dpci disconnect": {
	short: "Break the connection a communication interface holds"
	options: object: short: "The communication interface to disconnect, written dpci.N"
}

"object dpdcei create": options: {
	engine: short: "The engine, compression or decompression"
	priority: {
		short: "The priority of the engine's queue, 1 to 8"
		long:  "The board does not report it back, so the answer shows it as unknown."
		invalid: range: _from_one
	}
}

"object dpdmai create": {
	invalid: count: "--priorities lists {given}; give exactly two, written A,B"
	options: {
		"num-queues": {
			short: "The number of queues, 1 to 16"
			invalid: range: _from_one
		}
		priorities: {
			short: "The two queue priorities, each 1 to 8, written A,B"
			long:  "The board does not report them back, so the answer shows them as unknown."
			invalid: range: _from_one
		}
	}
}

"object dprtc create": long: "The board holds one real-time clock; a second create is refused."
"object dprtc destroy": long: """
	The kernel time-stamps with the board's one real-time clock. A
	destroyed clock returns when the board reboots.
	"""
"object dprtc unbind": long: """
	A real-time clock bound to a driver cannot be destroyed; unbind it
	first. The kernel stops time stamping when it loses the clock.
	"""

"object dpdbg create": {
	long: """
		The board holds one debug object, in the root container; a second
		create is refused.
		"""
}
