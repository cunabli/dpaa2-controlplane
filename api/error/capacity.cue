// E02xx (E0200-E0299): capacity and admission.
package error

E0200: {
	name:    "container-budget-exceeded"
	summary: "The run would create more pool objects than the container has free."
	detail:  "the {family} pool of the container has {free} free, and the run needs {needed}"
	explanation: """
		The tool counted the pool objects the run would create, family by
		family (dpbp, dpio, dpcon, dpmcp), and one family's count is larger
		than the free headroom it observed in the container's pool.

		Each create draws one object from that pool. A run that draws past
		the free headroom would meet the firmware's no-resources refusal part
		way through the run.

		The check runs before any change, so the run was refused and nothing
		was created. The message names the family, the count the run needs
		and the free headroom.
		"""
}

E0201: {
	name:    "board-budget-exceeded"
	summary: "The run would create more objects than the board-wide pool has free."
	detail:  "the board-wide {family} pool has {free} free, and the run needs {needed}"
	explanation: """
		What the run would draw from one of the board's board-wide pools is
		larger than the free count the Management Complex reports for it.

		Besides each container's pool, the Management Complex keeps
		board-wide pools that every create of some families draws from; a
		demux draws from the buffer-pool row. These can run short while a
		container still shows headroom, when the hardware side has drained
		them, and a create past them is refused by the firmware.

		The check runs before any change, so the run was refused and nothing
		was created. The message names the pool, the draw and the free count.
		"""
}

E0202: {
	name:    "switch-fdb-budget-exceeded"
	summary: "The run would create more switch forwarding tables than the board has free."
	detail:  "the board has {free} switch forwarding tables free, and the run needs {needed}"
	explanation: """
		The switch forwarding tables the run would take are more than the
		free headroom the tool knows of.

		Each hardware switch the run creates takes forwarding tables from a
		board-wide budget. That budget cannot be read from the board, so the
		tool holds a figure measured on the board for it.

		The check runs before any change, so the run was refused and nothing
		was created. The message names the draw and the headroom.
		"""
}

E0203: {
	name:    "dpio-seat-ceiling"
	summary: "One more dpio would exceed the ceiling of its kind of consumer."
	detail:  "the {regime} dpio seats hold {count}, at their ceiling of {ceiling}, so one more cannot be created"
	explanation: """
		A dpio create would take its kind of consumer past that kind's
		ceiling.

		A dpio is a seat for one consumer: the kernel binds one per online
		CPU, and a userspace-poll process takes two per worker thread. The
		kernel refuses a dpio beyond its online CPU count.

		The create is refused before it is sent; no dpio is created. The
		message names the kind of seat, the current count and the ceiling.
		"""
}

E0204: {
	name:    "pool-shrink-below-use"
	summary: "The intent needs fewer pool objects than are already in use."
	detail:  "the intent needs {requirement} {family}, but live consumers hold {drawn}, and the tool removes only free ones"
	explanation: """
		The intent now derives fewer pool objects of a family (dpbp, dpmcp or
		dpcon) than consumers have already drawn from the pool.

		The tool shrinks a pool only by removing objects that are free. The
		objects in use belong to live consumers, and the tool never tears
		down a live consumer to reach them.

		Nothing is removed, and the pool stays as it is. The message names
		the family, the derived count and the count in use.
		"""
}
