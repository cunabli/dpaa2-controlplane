// E04xx (E0400-E0499): the board and firmware.
package error

E0400: {
	name:    "firmware-refused"
	summary: "The board's Management Complex refused a command with a status."
	explanation: """
		The firmware of the board's Management Complex answered a command
		with a status other than success. The JSON report carries the raw
		status as a number in firmware_status.

		The status is the firmware's reason: for example 4 means no
		privilege, 6 a configuration error and 8 no resources.

		The firmware did not carry out the command.
		"""
}

E0401: {
	name:    "refused-before-firmware"
	summary: "The backend refused the operation by its own check, before the firmware saw it."
	detail:  "the backend refused it by its own check: {reason}"
	explanation: """
		The backend that carries commands to the Management Complex refused
		an operation by one of its own checks, so no command was sent.

		The backend checks some operations before it sends them. It refuses
		to destroy, move or change the plugged state of an object that a
		kernel driver is bound to. It refuses to act on an object that no
		container on the board lists. It refuses to move a plugged object,
		because the firmware moves only unplugged objects between
		containers. It refuses a plugged-state change that does not say
		which state. It refuses to update the MAC address of a network
		interface created without MAC filtering. When the restool backend
		fails without a firmware status, its failure also has this code.
		When the operation was on a container, the refusal is reported as
		that container's cause.

		No command reached the firmware, so the operation did not happen
		and the object is as it was. The message carries the backend's own
		sentence, which says which check refused.
		"""
}

E0402: {
	name:    "portal-busy"
	summary: "The Management Complex portal stayed busy for the whole retry window."
	detail:  "the portal was still busy after {attempts} attempts"
	explanation: """
		The command portal of the Management Complex answered busy on every
		attempt within the tool's bounded retry window.

		The kernel lets one program at a time open the command portal of
		the root container, so the restool backend cannot open it while
		another program holds it. On the direct portal path, the kernel or
		the firmware answers busy while the portal is occupied. A busy
		answer means nothing ran on the firmware, so the tool resends the
		same command until the window ends.

		Nothing ran on the firmware for this command. The message names the
		number of attempts.
		"""
}

E0403: {
	name:    "portal-refusal-ambiguous"
	summary: "The portal refused, but no status came back to say whether the firmware or the kernel refused."
	explanation: """
		The command portal returned an error and no firmware status.

		In this case the kernel turns the firmware's answer into an error
		of its own and returns nothing else, so whether the firmware or the
		kernel refused cannot be told. Where exactly one firmware status
		matches that error, the JSON report carries it in firmware_status,
		inferred and not read.

		The command did not take effect.
		"""
}

E0404: {
	name:    "container-permission-missing"
	summary: "A container lacks the permission an operation needs."
	detail:  "the container lacks the {permission} permission"
	explanation: """
		A container operation needs an option bit of the container that is
		not set: spawn, allocation or topology-changes.

		The firmware enables creating child containers, allocating objects
		and changing connections only for a container created with the
		matching bit; without it, it refuses with status 6, 8 or 4. This is
		a missing permission, not a lack of resources.

		The operation did not happen. The message names the container and
		the missing permission.
		"""
}

E0405: {
	name:    "container-pool-exhausted"
	summary: "A container was allowed to allocate, but its resource pool ran out."
	explanation: """
		The firmware refused a container operation with no resources while
		the container's allocation permission was set.

		Because the container may allocate, the no-resources status is a
		real shortage of its resource pool, not a missing permission.

		The operation did not happen. The message names the container.
		"""
}

E0406: {
	name:    "container-locked"
	summary: "A container is locked, so creating, destroying and assigning objects in it are refused."
	explanation: """
		The firmware refused a structural operation in a container whose part
		of the hierarchy is locked.

		A lock set on a container removes create, destroy, assign, unassign
		and lock from it and everything below it, while reads keep working.

		The operation did not happen and the container is unchanged. The
		message names the container.
		"""
}

E0407: {
	name:    "plugged-object-move"
	summary: "An object cannot move between containers while it is plugged."
	explanation: """
		A move of an object to another container was asked for while the
		object is plugged.

		The firmware moves an object between containers only while it is
		unplugged. The backend applies the same rule before it sends a move.

		The tool does not plan the move; the object stays in its container.
		The message names the container concerned.
		"""
}

E0408: {
	name:    "container-not-assignable"
	summary: "A container is not in a state that accepts new objects."
	explanation: """
		A create or an assign targets a container that is not unplugged and
		assignable: it is plugged, emptied or destroyed, for example.

		Objects can be created in or assigned to a container only in that
		state, so the step cannot be expressed.

		The tool does not plan the step and sends no command. The message
		names the container.
		"""
}

E0409: {
	name:    "container-resident-plugged"
	summary: "A container could not be destroyed because an object in it is still plugged."
	explanation: """
		The firmware answered a container destroy as busy because an object
		inside the container is still plugged.

		The firmware does not destroy a container while one of its objects is
		still plugged.

		The container survives with its objects. The message names the
		container.
		"""
}

E0410: {
	name:    "link-end-held"
	summary: "A link end is connected to another peer than the plan names."
	detail:  "{object} is connected to {peer}, but the intent wires it to {wanted}"
	explanation: """
		One end of a link is already connected on the board to a different
		object than the intent wires it to.

		The firmware connects two ends only while both are unconnected, so a
		new connection needs a disconnect first. The tool refuses rather
		than rewire a live connection silently.

		Nothing was changed in this pass for the links. The message names
		the end, the peer it faces now and the planned peer.
		"""
}

E0411: {
	name:    "demux-uplink-held"
	summary: "The demux uplink is connected to another dpmac than the planned one."
	detail:  "the demux uplink is connected to {observed}, not the dpmac the intent names, and the tool does not move a connected uplink"
	explanation: """
		The existing demux of a shared uplink faces a different dpmac than
		the one the intent names.

		The tool does not disconnect an uplink that is in use. Disconnect it
		with object dpdmux disconnect, or destroy the demux, and apply again.

		Nothing was sent for that shared uplink. The message names the dpmac
		the uplink faces now.
		"""
}

E0412: {
	name:    "demux-settings-drifted"
	summary: "An existing demux has settings that differ from intent and cannot change in place."
	explanation: """
		The demux on the board differs from the intent in its method, its
		interface count or its table sizes.

		Those settings are fixed when a demux is created and cannot change in
		place; only destroying and recreating it would bring them back, and
		the tool refuses drift rather than repair it that way.

		Nothing was sent for that shared uplink.
		"""
}

E0413: {
	name:    "kernel-container-vfio-bound"
	summary: "A container meant for the kernel is bound to the userspace driver."
	detail:  "container {container} is bound to the userspace driver, so the kernel does not see its interfaces"
	explanation: """
		A container whose objects the kernel should drive is bound to the
		VFIO driver for userspace instead.

		While VFIO holds the container, the kernel does not see its network
		interfaces. The tool never moves a kernel container away from VFIO by
		itself.

		The tool changed nothing for the container, and its interfaces stay
		hidden from the kernel. The message names the container.
		"""
}

E0414: {
	name:    "shared-uplink-unobservable"
	summary: "A shared uplink exists on the board but could not be read back."
	detail:  "shared uplink {uplink} could not be read back, so the run judged nothing for it"
	explanation: """
		The demux a shared uplink needs is on the board, but what was read
		back of it lacks a fact the run judges it by: its method, its
		interface count, or the connection of one of its interfaces. The read
		itself did not fail, and what left the fact out is not known.

		Judging such a demux as absent would plan a second one, and judging a
		missing interface as unconnected would wire it again, so the run
		judges nothing for it.

		Nothing was sent for that shared uplink. Shared uplinks that read
		back in full were still acted on, and the run stopped before the
		steps that follow. The message names the shared uplink.
		"""
}

E0415: {
	name:    "object-not-found"
	summary: "The board holds no object with the identity asked for."
	detail:  "{object} is not held by {container}"
	explanation: """
		A read named an object that the container it was looked up in does
		not hold.

		The tool shows only what the board reports. The board reports
		nothing for an object it does not hold.

		Nothing was read for the object and the board is unchanged. The
		message names the object and the container it was looked up in.
		"""
}

E0416: {
	name:    "board-not-accessible"
	summary: "A read of the board did not happen because a container's device could not be used."
	detail:  "{object} could not be read: {reason}"
	explanation: """
		The tool reads the board through the device of the root container,
		and some facts of an object through the device of the container
		that holds it, and that read did not happen. The device is
		missing, the caller may not open it, or the kernel does not allow
		that command.

		The board gives those facts through that device only, so the tool
		cannot show the object in full, and cannot run a command at all
		when the root container's device does not open. It shows nothing
		rather than a report with facts left out.

		Nothing was read and the board is unchanged. The message names the
		object or the device and carries the reason the read did not
		happen.
		"""
}

E0417: {
	name:    "interface-not-bound"
	summary: "The kernel driver did not take a network interface after its bind."
	detail:  "the kernel driver did not take {dpni}"
	explanation: """
		The board accepted the bind of a network interface, and the kernel
		driver does not hold the interface after it.

		The container that holds the interface has a free object of every
		family the driver needs, so why the driver did not take it is not
		known.

		The interface has no driver and no kernel interface name. Nothing
		was undone.
		"""
}

E0418: {
	name:    "interface-bind-deferred"
	summary: "The kernel put off the bind of a network interface for lack of free objects."
	detail:  "the kernel driver did not take {dpni}: its container has no free {missing}"
	explanation: """
		The board accepted the bind of a network interface, and the kernel
		driver does not hold the interface after it.

		The kernel driver takes an interface only when the container that
		holds it has a free buffer pool, a free command portal, and a free
		concentrator with an I/O object to serve it. The container lacks a
		free object of the families the message names, so the kernel puts
		the bind off.

		The interface has no driver and no kernel interface name. Nothing
		was undone.
		"""
}

E0419: {
	name:    "still-bound"
	summary: "An object is still held by its driver after its unbind."
	detail:  "{object} is still held by {driver} after the unbind"
	explanation: """
		The kernel accepted the unbind of an object, an interface or a
		container, and a driver still holds the object after it.

		The tool reads the driver back after each unbind and does not take
		the accepted write as proof. Why the driver stayed is not known.

		The object keeps its driver. The message names the driver that
		holds it.
		"""
}

E0420: {
	name:    "mac-not-set"
	summary: "A network interface still reads another MAC after its MAC was set."
	detail:  "{dpni} still reads MAC {read}; the board accepted {asked} and did not apply it"
	explanation: """
		The board accepted a new primary MAC address for a network
		interface, and the interface reads another address after it.

		The tool reads the address back after each set and does not take
		the accepted command as proof. Why the board kept the old address
		is not known.

		The interface keeps the address it reads. A label set in the same
		command was set before the address and stays. The message names
		the address asked for and the one the interface reads.
		"""
}

E0421: {
	name:    "label-not-set"
	summary: "An object still reads another label after its label was set."
	detail:  "{object} still reads its label as {read}; the board accepted {asked} and did not apply it"
	explanation: """
		The board accepted a new label for an object, and the object reads
		another label after it.

		The tool reads the label back after each set and does not take the
		accepted command as proof. Why the board kept the old label is not
		known.

		The object keeps the label it reads, and nothing after the label
		was sent. The message names the label asked for and the one the
		object reads.
		"""
}

E0422: {
	name:    "placement-not-set"
	summary: "An object does not read the container or the plugged state the board accepted for it."
	detail:  "{object} still reads held in {container}, plugged {plugged}; the board accepted the change and did not apply it"
	explanation: """
		The board accepted an assign, an unassign or the plug of a connect,
		and the object does not read the container or the plugged state
		that act asked for.

		The tool reads the container that holds the object and its plugged
		state back after each such act and does not take the accepted
		command as proof. Why the board kept the old placement is not
		known.

		The object stays where it reads, and nothing after that act was
		sent. The message names the container and the plugged state the
		object reads.
		"""
}

E0423: {
	name:    "connection-not-set"
	summary: "An object is not connected to the peer the board accepted for it."
	detail:  "{object} is not connected to {asked}; the board accepted the connect and did not apply it"
	explanation: """
		The board accepted the connect of an object to a peer, and the
		object does not read that peer after it.

		The tool reads the connection back after each connect and does not
		take the accepted command as proof. Why the board did not connect
		the two is not known.

		The object keeps the connection it reads. The message names the
		peer asked for.
		"""
}

E0424: {
	name:    "still-connected"
	summary: "An object is still connected after its disconnect."
	detail:  "{object} is still connected to {peer} after the disconnect"
	explanation: """
		The board accepted the disconnect of an object, and the object
		still reads a peer after it.

		The tool reads the connection back after each disconnect and does
		not take the accepted command as proof. Why the connection stayed
		is not known.

		The object keeps its connection. The message names the peer it
		still faces.
		"""
}

E0425: {
	name:    "driver-not-set"
	summary: "A container is not bound to the driver the kernel accepted for it."
	detail:  "{dprc} is not bound to {asked}; the kernel accepted the bind and did not apply it"
	explanation: """
		The kernel accepted the bind of a container to a driver, and the
		container does not read that driver after it.

		The tool reads the driver back after each bind and does not take
		the accepted write as proof. Why the driver did not take the
		container is not known.

		The container keeps the driver it reads, or none. Nothing was
		undone. The message names the driver asked for.
		"""
}

E0426: {
	name:    "driver-override-not-set"
	summary: "A container does not read the driver override that was set."
	detail:  "{dprc} does not read the driver override {asked} after it was set"
	explanation: """
		The kernel accepted the driver override of a container, and the
		container does not read that override after it.

		The override names the driver the next bind hands the container
		to. The tool reads it back before the bind and does not take the
		accepted write as proof. Why the override did not take is not
		known.

		No bind was sent. The message names the override asked for.
		"""
}

E0427: {
	name:    "connection-cannot-be-broken"
	summary: "A disconnect was asked of a connection the firmware cannot break."
	detail:  "{object} is connected to {peer}, and the firmware cannot break a connection between a demux and a network interface; destroy {peer} or the demux to remove it"
	explanation: """
		A command asks to disconnect a network interface from a demux.

		The firmware accepts that connection and then refuses to break it,
		from either end. Only destroying the network interface or the demux
		removes it.

		The command is refused before any act; nothing is sent to the board.
		"""
}

E0428: {
	name:    "only-one-per-board"
	summary: "The board holds one object of a family, and it already exists."
	detail:  "the board holds one {family} and {object} exists"
	explanation: """
		The firmware keeps one real-time clock and one debug object per
		board, so a second object of either family cannot be created.

		The tool reads the containers before it creates one of these
		objects, and refuses when one is already listed.

		Nothing is sent to the board, and the existing object is unchanged.
		"""
}

E0429: {
	name:    "priority-counts-differ"
	summary: "The two communication interfaces have different numbers of priority levels."
	detail:  "the priority level count of {object} is {priorities} and of {peer} is {peer_priorities}; the two ends of a connection must match"
	explanation: """
		The board accepts a connection between two communication interfaces
		with different numbers of priority levels. Each end then reports its
		own number as the other's, so nothing shows how many levels the
		connection carries.

		The tool reads both ends before it connects them, and refuses when
		they differ.

		Nothing is sent to the board, and both interfaces are unchanged.
		Create both ends with the same --num-priorities.
		"""
}

E0430: {
	name:    "driver-takes-no-new-object"
	summary: "The kernel's driver for this family takes no object created after boot."
	detail:  "the kernel's driver holds {served} and takes no other {family} until reboot; leave the object unplugged, or use a container the kernel does not serve"
	explanation: """
		The kernel's driver for some families serves only the objects present
		when the board boots. Each processor takes one I/O portal at boot, and
		the first crypto interface registers its algorithms for the whole boot.

		An object of such a family that is plugged later, in a container the
		kernel serves, is probed by that driver and refused. It stays without
		a driver until the board reboots.

		The tool reads whether a driver already holds an object of the family,
		and refuses a create or an assign that would plug another one where
		the kernel serves. Create the object with --plug false, or in a child
		container meant for another consumer. Nothing is sent to the board,
		and the existing object is unchanged.
		"""
}
