// E01xx (E0100-E0199): the intent file and intent refusals.
package error

E0100: {
	name:    "invalid-intent"
	summary: "The intent, or a value derived from it, was refused as invalid."
	detail:  "{reason}"
	explanation: """
		The tool could not accept a value as valid. Either the intent file
		does not read as a valid intent document, or one of its values, or a
		value the tool derives from it, falls outside the range the board's
		Management Complex accepts, or two objects on the board carry the same
		name in one container so the tool cannot tell which one is meant.

		The tool reads every value through checks that hold what the firmware
		and the intent format accept; a value outside them is refused rather
		than passed on. The message carries the reader's own words and names
		the key, the construct or the board rows involved.

		The tool stops at the refused value; it sends no command built from
		it.
		"""
}

E0101: {
	name:    "tenant-not-declared"
	summary: "A construct names a tenant the intent does not declare."
	detail:  "{referrer} names tenant '{tenant}', which is not declared."
	explanation: """
		A port, a link end, a fabric's forwarder, a crypto block, an extra or
		a restricted tenant's pool names a tenant that has no table of its
		own in the intent.

		Every object the tool derives belongs to a tenant, and the tenant
		decides its container and its sizing. A construct whose tenant is not
		declared cannot be placed or sized.

		The intent is refused as a whole before anything is changed on the
		board; every broken rule of the intent is reported in the same pass.
		"""
}

E0102: {
	name:    "fabric-member-not-declared"
	summary: "A fabric member names a port, tenant or fabric that is not declared."
	detail:  "fabric '{fabric}': member {member} is not declared."
	explanation: """
		One member of a fabric resolves to no port, tenant or fabric the
		intent declares.

		A fabric is built over its members; a member that names nothing
		cannot be wired into it.

		The intent is refused as a whole before anything is changed on the
		board; every broken rule of the intent is reported in the same pass.
		"""
}

E0103: {
	name:    "fabric-contains-itself"
	summary: "A fabric lists itself, or its own forwarder, as a member."
	detail:  "fabric '{fabric}': member {member} is the fabric itself or its own forwarder."
	explanation: """
		A fabric lists its own name as a member; or a software fabric lists
		the tenant that forwards it, or another software fabric forwarded by
		the same tenant.

		Each of these makes the fabric a member of itself, which describes no
		wiring.

		The intent is refused as a whole before anything is changed on the
		board; every broken rule of the intent is reported in the same pass.
		"""
}

E0104: {
	name:    "construct-shared-in-container"
	summary: "Two or more tenants in one container hold interfaces of the same construct."
	detail:  "'{construct}': tenants {tenants} share one container and would each hold an interface for it."
	explanation: """
		Two or more tenants that share one container would each hold a
		network interface for the same construct.

		On the board, those interfaces carry only the construct's name, and
		they sit in the same container, so nothing would tell which tenant
		owns which one.

		The intent is refused as a whole before anything is changed on the
		board; every broken rule of the intent is reported in the same pass.
		"""
}

E0105: {
	name:    "port-mac-not-found"
	summary: "A port names a dpmac that the board does not have."
	detail:  "port '{port}': {dpmac} is not on this board."
	explanation: """
		The dpmac a port names is not among the physical MAC objects the
		board reports.

		Each port is anchored on a dpmac: its network interface is connected
		to that MAC. A port whose dpmac does not exist has nothing to attach
		to.

		The intent is refused as a whole before anything is changed on the
		board; every broken rule of the intent is reported in the same pass.
		"""
}

E0106: {
	name:    "port-mac-reserved"
	summary: "A port names a dpmac that is reserved for the management plane."
	detail:  "port '{port}': {dpmac} is reserved for the management plane; {reason}."
	explanation: """
		The dpmac a port names is reserved for the board's management plane:
		it anchors the board's own management interface.

		The tool never anchors a port on a reserved dpmac. The message carries
		the reason recorded for the reservation.

		The intent is refused as a whole before anything is changed on the
		board; every broken rule of the intent is reported in the same pass.
		"""
}

E0107: {
	name:    "port-mac-owned-elsewhere"
	summary: "A port names a dpmac that an object outside the intent already owns."
	detail:  "port '{port}': {dpmac} is already owned by '{owner}', which this intent does not declare."
	explanation: """
		The dpmac a port names is already held by an object that the board's
		boot-time layout created, not by anything this intent declares.

		The tool judges ownership by name: an object that carries none of the
		intent's names is not the tool's to take over. The message names the
		current owner.

		The intent is refused as a whole before anything is changed on the
		board; every broken rule of the intent is reported in the same pass.
		"""
}

E0108: {
	name:    "port-claimed-twice"
	summary: "Two ports use one dpmac, or one port is claimed by two fabrics or shared uplinks."
	detail:  "{dpmac} is claimed more than once, by {constructs}."
	explanation: """
		Two ports name the same dpmac, or one port is a member of two fabrics
		or shared uplinks, or of one of each.

		A dpmac connects to exactly one object on the board, and a fabric or
		a shared uplink takes the port's dpmac as one of its own interfaces.
		Two claimants would need the same connection twice.

		The intent is refused as a whole before anything is changed on the
		board; every broken rule of the intent is reported in the same pass.
		"""
}

E0109: {
	name:    "port-rate-too-high"
	summary: "A port asks for a rate above what its dpmac supports."
	detail:  "port '{port}': rate {rate} Mbps is above the {max_rate} Mbps its dpmac supports."
	explanation: """
		The rate declared for a port is higher than the maximum rate the
		board reports for its dpmac.

		The physical MAC cannot run faster than its maximum, so the port
		could not deliver the rate it declares. The message gives both rates
		in Mbps.

		The intent is refused as a whole before anything is changed on the
		board; every broken rule of the intent is reported in the same pass.
		"""
}

E0110: {
	name:    "hardware-fabric-not-kernel"
	summary: "A hardware fabric is forwarded by a tenant other than the kernel."
	detail:  "fabric '{fabric}': a hardware fabric is forwarded by the kernel only, not by '{forwarded_by}'."
	explanation: """
		A hardware fabric names a forwarder other than the kernel.

		A hardware fabric is built on the board's switch object, and only the
		kernel's switch driver can claim that object. A userspace stack has
		no way to bind one, so it joins a hardware fabric only as a member
		interface. The hardware itself moves the frames between the members;
		the kernel drives the switch.

		The intent is refused as a whole before anything is changed on the
		board; every broken rule of the intent is reported in the same pass.
		"""
}

E0111: {
	name:    "fabric-port-wrong-tenant"
	summary: "A fabric member port belongs to a tenant other than the fabric's forwarder."
	detail:  "fabric '{fabric}': member port '{port}' belongs to tenant '{tenant}', not to the fabric's forwarder."
	explanation: """
		A port that is a member of a fabric belongs to a tenant other than
		the one that forwards the fabric.

		The intent format requires a fabric's member ports to belong to its
		forwarder. The message names the fabric, the port and the port's
		tenant.

		The intent is refused as a whole before anything is changed on the
		board; every broken rule of the intent is reported in the same pass.
		"""
}

E0112: {
	name:    "nested-hardware-fabric"
	summary: "A hardware fabric lists another hardware fabric as a member."
	detail:  "fabric '{fabric}': member '{member}' is another hardware fabric; a hardware fabric cannot contain one."
	explanation: """
		A hardware fabric lists another hardware fabric as a member, which
		would connect one hardware switch to another.

		A switch-to-switch connection has not been verified on the board, so
		the tool does not build one.

		The intent is refused as a whole before anything is changed on the
		board; every broken rule of the intent is reported in the same pass.
		"""
}

E0113: {
	name:    "mac-table-too-large"
	summary: "A hardware fabric's MAC table size times its interface count exceeds the switch's limit."
	detail:  "fabric '{fabric}': mac_table_size {mac_table_size} x {num_ifs} interfaces = {total}, above the switch's limit of {bound}."
	explanation: """
		A hardware fabric's mac_table_size multiplied by its interface count
		is larger than 65535.

		The switch's total MAC table size is that product, and the firmware
		holds it in a 16-bit field, so it can be at most 65535. A larger
		total cannot be expressed, and the switch cannot be created.

		The intent is refused as a whole before anything is changed on the
		board; every broken rule of the intent is reported in the same pass.
		"""
}

E0114: {
	name:    "fabric-too-many-members"
	summary: "A hardware fabric has more interfaces than the switch can give forwarding tables."
	detail:  "fabric '{fabric}': {num_ifs} interfaces, above the {bound} a switch can give forwarding tables."
	explanation: """
		A hardware fabric derives more than 255 switch interfaces.

		The switch takes one forwarding table per interface, and the firmware
		holds the number of forwarding tables in one byte, so it can be at
		most 255. Had the tool gone on, the switch create would have failed
		in the middle of the run.

		The intent is refused as a whole before anything is changed on the
		board; every broken rule of the intent is reported in the same pass.
		"""
}

E0115: {
	name:    "software-fabric-mac-table"
	summary: "A software fabric declares mac_table_size, which only a hardware fabric uses."
	detail:  "fabric '{fabric}': mac_table_size is set, but a software fabric has no hardware MAC table to size."
	explanation: """
		A software fabric declares mac_table_size.

		mac_table_size sizes the MAC table of the board's hardware switch. A
		software fabric is forwarded by its tenant, which keeps its own
		table, so the key would size nothing.

		The intent is refused as a whole before anything is changed on the
		board; every broken rule of the intent is reported in the same pass.
		"""
}

E0116: {
	name:    "empty-hardware-fabric"
	summary: "A hardware fabric has no member interfaces."
	detail:  "fabric '{fabric}': a hardware fabric needs at least one member interface."
	explanation: """
		A hardware fabric derives no switch interface.

		The Management Complex creates a switch only with 1 to 65535
		interfaces, so a switch with none cannot be created.

		The intent is refused as a whole before anything is changed on the
		board; every broken rule of the intent is reported in the same pass.
		"""
}

E0117: {
	name:    "unknown-rate-class"
	summary: "A userspace-poll tenant uses a port rate the tool has no sizing for."
	detail:  "tenant '{tenant}': its ports run at {rates} Mbps, and the tool has no sizing for at least one of these rates."
	explanation: """
		A userspace-poll tenant terminates a port whose rate is not in the
		tool's table of known rates.

		The tool derives a userspace-poll tenant's worker thread count from
		the rates of its ports, using measured figures for each known rate.
		For a rate it has no figure for, it cannot size the tenant.

		The intent is refused as a whole before anything is changed on the
		board; every broken rule of the intent is reported in the same pass.
		"""
}

E0118: {
	name:    "core-budget-exceeded"
	summary: "A tenant needs more worker threads than its max_cores allows."
	detail:  "tenant '{tenant}': its ports need {t} worker threads, above its max_cores of {max_cores}."
	explanation: """
		The worker thread count the tool derives for a userspace-poll tenant
		is above the tenant's declared max_cores.

		The thread count follows from the ports the tenant terminates, and
		the tool never shares out fewer threads than those ports need.

		The intent is refused as a whole before anything is changed on the
		board; every broken rule of the intent is reported in the same pass.
		"""
}

E0119: {
	name:    "too-many-queues"
	summary: "A tenant's derived queue count per interface is above what an interface can carry."
	detail:  "tenant '{tenant}': {num_queues} queues per interface, above the {hi} an interface can carry."
	explanation: """
		A tenant's derived queue count per network interface is above 32.
		The count is one queue per worker thread for a userspace-poll tenant,
		and one per CPU for a kernel-netlink tenant.

		A network interface carries at most 32 queues, and a larger count
		cannot be expressed in its create command. The tool refuses rather
		than fall back to a firmware default the tenant did not ask for.

		The intent is refused as a whole before anything is changed on the
		board; every broken rule of the intent is reported in the same pass.
		"""
}

E0120: {
	name:    "extra-family-not-allowed"
	summary: "An extra asks for an object family that extras cannot add."
	detail:  "tenant '{tenant}': an extra cannot add {family}; only dpio, dpbp, dpmcp and dpcon."
	explanation: """
		An entry of the extra table names a family other than dpio, dpbp,
		dpmcp or dpcon.

		The extra table may raise only those four companion families; the
		intent format accepts no other.

		The intent is refused as a whole before anything is changed on the
		board; every broken rule of the intent is reported in the same pass.
		"""
}

E0121: {
	name:    "extra-count-not-positive"
	summary: "An extra asks for a count below one."
	detail:  "tenant '{tenant}': extra {family} has count {count}; it must be at least 1."
	explanation: """
		An entry of the extra table has a count below one.

		An extra only adds objects on top of what the tool derives; it never
		lowers a count. A count of zero or less adds nothing.

		The intent is refused as a whole before anything is changed on the
		board; every broken rule of the intent is reported in the same pass.
		"""
}

E0122: {
	name:    "crypto-flows-not-positive"
	summary: "A crypto block asks for fewer than one flow."
	detail:  "tenant '{tenant}': crypto block {ordinal} has flows {flows}; it must be at least 1."
	explanation: """
		A crypto block declares flows below one.

		A crypto block sizes its own accelerator by its flows; with no flow
		there is no accelerator to size. The message gives the block's
		position among the crypto blocks, counted from one.

		The intent is refused as a whole before anything is changed on the
		board; every broken rule of the intent is reported in the same pass.
		"""
}

E0123: {
	name:    "crypto-flows-over-device"
	summary: "A crypto block asks for more flows than one accelerator can carry."
	detail:  "tenant '{tenant}': crypto block {ordinal} asks for {flows} flows, above the {max_flows} one accelerator carries."
	explanation: """
		A crypto block declares more than 16 flows.

		One crypto block becomes one accelerator object, and one accelerator
		carries at most 16 queue pairs. The tool refuses the block rather
		than quietly give it fewer.

		The intent is refused as a whole before anything is changed on the
		board; every broken rule of the intent is reported in the same pass.
		"""
}

E0124: {
	name:    "object-ceiling-exceeded"
	summary: "The intent needs more objects of a family than the board can hold."
	detail:  "{family}: the intent needs {needed} objects, above the board's ceiling of {available}."
	explanation: """
		Counting every object the intent derives, one family needs more than
		the measured ceiling for that family on this board.

		The ceiling is a fixed figure measured on the board, not a free count
		that changes as objects come and go, so no run could build that many.

		The intent is refused as a whole before anything is changed on the
		board; every broken rule of the intent is reported in the same pass.
		"""
}

E0125: {
	name:    "dataplane-not-sized"
	summary: "A tenant declares a dataplane the tool cannot size yet."
	detail:  "tenant '{tenant}': dataplane {dataplane} cannot be sized yet."
	explanation: """
		A tenant declares a dataplane the tool has no sizing rule for. Today
		this is userspace-event.

		The tool derives a tenant's objects from its dataplane, and sizes
		only kernel-netlink and userspace-poll. It refuses a tenant it cannot
		size rather than invent counts.

		The intent is refused as a whole before anything is changed on the
		board; every broken rule of the intent is reported in the same pass.
		"""
}

E0126: {
	name:    "pool-holder-not-public"
	summary: "A restricted tenant's pool names a tenant that is not public."
	detail:  "tenant '{tenant}': its pool names '{holder}', which is not a public tenant."
	explanation: """
		A restricted tenant's pool names a tenant that is not public.

		A restricted tenant lives inside the container of the tenant its pool
		names, and only a public tenant accepts other tenants into its
		container.

		The intent is refused as a whole before anything is changed on the
		board; every broken rule of the intent is reported in the same pass.
		"""
}

E0127: {
	name:    "pool-holder-chained"
	summary: "A restricted tenant's pool holder is itself restricted."
	detail:  "tenant '{tenant}': its pool names '{holder}', which itself draws from a pool."
	explanation: """
		A restricted tenant's pool names a tenant that is itself restricted.

		The intent format does not allow pools to chain: a restricted tenant
		must draw from a holder that has no pool of its own.

		The intent is refused as a whole before anything is changed on the
		board; every broken rule of the intent is reported in the same pass.
		"""
}

E0128: {
	name:    "pool-dataplane-mismatch"
	summary: "A restricted tenant's dataplane differs from its pool holder's."
	detail:  "tenant '{tenant}': its dataplane {drawer} differs from its pool holder's {holder}."
	explanation: """
		A restricted tenant's dataplane differs from the dataplane of its
		pool holder. A tenant that draws from the kernel counts as drawing
		from a kernel-netlink holder.

		The intent format requires a restricted tenant and its holder to
		share one dataplane.

		The intent is refused as a whole before anything is changed on the
		board; every broken rule of the intent is reported in the same pass.
		"""
}

E0129: {
	name:    "link-self-loop"
	summary: "A link joins a tenant to itself."
	detail:  "link '{link}': both ends are the same tenant."
	explanation: """
		Both ends of a link resolve to the same tenant; two ends that both
		mean the kernel count as the same tenant.

		A link is a wire between the interfaces of two distinct tenants. With
		one tenant at both ends there is nothing to wire.

		The intent is refused as a whole before anything is changed on the
		board; every broken rule of the intent is reported in the same pass.
		"""
}

E0130: {
	name:    "rename-name-in-use"
	summary: "A rename's former name is still declared by another construct."
	detail:  "'{construct}': renamed from '{from}', a name another construct still uses."
	explanation: """
		A construct says it was renamed from a name that another construct of
		the intent still uses, and that other construct is not renamed away.

		A rename tells the tool that what the board holds under the former
		name now belongs to the renamed construct. With the former name still
		declared, two constructs would claim the same name.

		The intent is refused as a whole before anything is changed on the
		board; every broken rule of the intent is reported in the same pass.
		"""
}

E0131: {
	name:    "kernel-tenant-declared"
	summary: "The intent declares a tenant named kernel."
	detail:  "a tenant named 'kernel' is declared; that name is reserved."
	explanation: """
		The intent declares a tenant named kernel with settings of its own.

		The name kernel is reserved for the tool's own kernel tenant, which
		every intent has without declaring it. A second tenant of that name
		would be a different tenant under the reserved name.

		The intent is refused as a whole before anything is changed on the
		board; every broken rule of the intent is reported in the same pass.
		"""
}

E0132: {
	name:    "steering-tenant-not-declared"
	summary: "A shared uplink's steered_by names a tenant that is not declared."
	detail:  "shared uplink '{shared_uplink}': steered_by names tenant '{tenant}', which is not declared."
	explanation: """
		The tenant a shared uplink names in steered_by is not declared. The
		kernel is no exception here.

		The steering tenant's dataplane decides how the demux steers traffic,
		and an undeclared tenant, the kernel included, derives no demux to
		wire.

		The intent is refused as a whole before anything is changed on the
		board; every broken rule of the intent is reported in the same pass.
		"""
}

E0133: {
	name:    "uplink-port-not-declared"
	summary: "A shared uplink's uplink names a port that is not declared."
	detail:  "shared uplink '{shared_uplink}': uplink names port '{port}', which is not declared."
	explanation: """
		The port a shared uplink names in uplink is not declared.

		A shared uplink shares the dpmac of a declared port; without the port
		there is no dpmac to share.

		The intent is refused as a whole before anything is changed on the
		board; every broken rule of the intent is reported in the same pass.
		"""
}

E0134: {
	name:    "consumer-not-declared"
	summary: "A shared uplink lists a consumer that is not a declared tenant."
	detail:  "shared uplink '{shared_uplink}': consumer '{tenant}' is not a declared tenant."
	explanation: """
		One of the consumers a shared uplink lists is not a declared tenant.

		Each consumer gets one downlink of the demux, wired to that tenant's
		interface; an undeclared tenant has no interface to wire.

		The intent is refused as a whole before anything is changed on the
		board; every broken rule of the intent is reported in the same pass.
		"""
}

E0135: {
	name:    "shared-uplink-no-consumers"
	summary: "A shared uplink lists no consumers."
	detail:  "shared uplink '{shared_uplink}': it lists no consumers; a demux needs at least one."
	explanation: """
		A shared uplink lists no consumers.

		Each consumer gets one downlink interface of the demux, and the
		Management Complex creates a demux only with 1 to 65535 interfaces.
		With no consumer the demux cannot be created.

		The intent is refused as a whole before anything is changed on the
		board; every broken rule of the intent is reported in the same pass.
		"""
}

E0136: {
	name:    "consumer-listed-twice"
	summary: "A shared uplink lists the same consumer more than once."
	detail:  "shared uplink '{shared_uplink}': consumer '{tenant}' is listed more than once."
	explanation: """
		A shared uplink lists the same consumer more than once.

		Each consumer gets exactly one downlink. A repeated consumer would
		wire two downlinks to one network interface.

		The intent is refused as a whole before anything is changed on the
		board; every broken rule of the intent is reported in the same pass.
		"""
}

E0137: {
	name:    "too-many-consumers"
	summary: "A shared uplink lists more consumers than a demux can have interfaces."
	detail:  "shared uplink '{shared_uplink}': {num_ifs} consumers, above the {bound} a demux can have."
	explanation: """
		A shared uplink lists more than 65535 consumers.

		The demux's interface count is held in a 16-bit field, so it can be
		at most 65535. Had the tool gone on, the demux create would have
		failed in the middle of the run.

		The intent is refused as a whole before anything is changed on the
		board; every broken rule of the intent is reported in the same pass.
		"""
}

E0138: {
	name:    "uplink-port-wrong-tenant"
	summary: "A shared uplink's port belongs to a tenant other than the one that steers it."
	detail:  "shared uplink '{shared_uplink}': uplink port '{port}' belongs to tenant '{tenant}', not to the steering tenant '{steered_by}'."
	explanation: """
		The uplink port of a shared uplink belongs to a tenant other than the
		one named in steered_by.

		The intent format requires the uplink port to belong to its steering
		tenant, as it requires a fabric's member ports to belong to the
		fabric's forwarder.

		The intent is refused as a whole before anything is changed on the
		board; every broken rule of the intent is reported in the same pass.
		"""
}

E0139: {
	name:    "construct-not-buildable"
	summary: "The intent declares a construct this tool cannot build yet."
	detail:  "'{label}': the tool cannot create a {family} yet, and building the rest would leave it out."
	explanation: """
		The plan names an object of a family this build of the tool has no
		way to create.

		Building the rest of the plan and leaving that object out would drop
		part of the intent silently, so the tool refuses instead.

		The refusal comes while planning, before any change; nothing on the
		board changes. The message names the construct and its family.
		"""
}

E0140: {
	name:    "switch-vendor-shape"
	summary: "A switch asks for the vendor tool's default flooding and broadcast settings, which the kernel cannot bind."
	explanation: """
		A switch is asked for with the vendor scripts' default shape:
		flooding per VLAN and broadcast per object.

		The kernel's switch driver binds a switch only when flooding and
		broadcast are both set per forwarding table. A switch of the vendor
		shape would be created on the board but stay unbound by the
		kernel.

		The switch is refused before it exists; nothing is created.
		"""
}

E0141: {
	name:    "switch-not-bindable"
	summary: "A switch's create settings are ones the kernel switch driver cannot bind."
	explanation: """
		A switch is asked for with create settings that break one of the
		kernel switch driver's conditions for binding it.

		The driver binds a switch only when its control interface is enabled,
		flooding and broadcast are set per forwarding table, and it has at
		least as many forwarding tables as interfaces. Otherwise it refuses
		the switch, which would then stay on the board unbound.

		The switch is refused before it exists; nothing is created.
		"""
}

E0142: {
	name:    "switch-port-out-of-range"
	summary: "A switch interface beyond the switch's interface count was named."
	detail:  "the switch was created with {num_ifs} interfaces, numbered from 0, and that count cannot change; asked for: {offending}"
	explanation: """
		A plan or a command names a switch interface at or beyond the
		switch's interface count.

		A switch's interface count is fixed when it is created and cannot
		change afterwards, so an interface beyond it does not exist.

		The plan or the command is refused before any step; nothing is sent
		for that switch.
		"""
}

E0143: {
	name:    "crypto-queues-out-of-range"
	summary: "An accelerator asks for a queue count outside 1 to 16."
	explanation: """
		A crypto accelerator is asked for with a queue count below 1 or above
		16.

		The firmware's create definition for an accelerator has room for at
		most 16 queues, and the restool backend's parser refuses any count
		outside 1 to 16. Whether the firmware itself refuses another count
		is not known.

		The request is refused before any command is built; nothing is sent.
		"""
}

E0144: {
	name:    "crypto-priority-count-mismatch"
	summary: "An accelerator's priority list does not have one entry per queue."
	explanation: """
		A crypto accelerator is asked for with a number of priorities that
		differs from its queue count.

		The firmware's create definition gives each queue one priority. The
		restool backend's parser refuses a list of another length. Whether
		the firmware itself refuses it is not known.

		The request is refused before any command is built; nothing is sent.
		"""
}

E0145: {
	name:    "crypto-priority-out-of-range"
	summary: "An accelerator's queue priority is outside 1 to 8."
	explanation: """
		A crypto accelerator is asked for with a queue priority of 0 or above
		8.

		The restool backend's parser accepts queue priorities from 1 to 8
		only. Whether the firmware itself refuses another value is not
		known.

		The request is refused before any command is built; nothing is sent.
		"""
}

E0146: {
	name:    "dead-interface-option"
	summary: "A network interface create option was asked for that is not part of the firmware's create contract."
	detail:  "option {option} cannot be set when a network interface is created."
	explanation: """
		A network interface is asked for with a create option the tool cannot
		express: the create-time MAC address, one of the max_ sizing fields of
		an older firmware interface, or num_rx_tcs.

		The restool backend lists the first group among its options but
		never applies them: it creates the interface, then exits with an
		error, which leaves an interface behind that the caller believes
		was not made. num_rx_tcs
		has a place in the firmware's create command, but no option of the
		restool backend sets it.

		The option is refused by name before any command is sent; no
		interface is created.
		"""
}

E0147: {
	name:    "demux-illegal-connection"
	summary: "A demux interface would face an object it cannot connect to."
	detail:  "demux interface {ifx} would connect to {peer}, but interface 0 takes only a dpmac and the others only a dpni."
	explanation: """
		A plan or a library call offers an object of the wrong kind to one
		interface of a demux.

		A demux connects its interface 0 to a dpmac only, and every other
		interface to a network interface only.

		It is refused before any step; nothing is sent for that demux.
		"""
}

E0148: {
	name:    "demux-interface-out-of-range"
	summary: "A demux interface beyond the demux's downlink count was named."
	detail:  "the demux was created with {num_ifs} downlinks, numbered from 1 after its uplink, interface 0, and that count cannot change; asked for: {interface}"
	explanation: """
		A command names a demux interface above the demux's downlink count.

		A demux has interface 0, its uplink, and one interface per downlink,
		numbered from 1. The count is fixed when the demux is created.

		The command is refused before any act; nothing is sent to the board.
		"""
}

E0149: {
	name:    "communication-interface-self-connection"
	summary: "A communication interface would be connected to itself."
	detail:  "{object} was named as both ends of the connection; a connection joins two different communication interfaces"
	explanation: """
		A command or a library call names one communication interface as
		both ends of a connection.

		A connection joins two different communication interfaces.

		It is refused before any act; nothing is sent to the board.
		"""
}
