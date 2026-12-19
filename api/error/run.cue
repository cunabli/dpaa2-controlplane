// E05xx (E0500-E0599): mid-run failure and rollback.
package error

// What each step of a run does, in plain words, keyed by step; the {step} slot of a mid-run
// failure's detail takes them.
steps: [=~"^[a-z]+(-[a-z]+)*$"]: =~"^[ -~]+$"
steps: {
	"pool-grow":       "growing the root container's object pools"
	"ports":           "setting up the ports"
	"containers":      "creating the containers"
	"population":      "creating the objects inside each container"
	"links":           "connecting the links"
	"switches":        "setting up the switches"
	"demuxes":         "setting up the demuxes of the shared uplinks"
	"container-prune": "removing the containers the intent no longer declares"
	"demux-prune":     "removing the demuxes the intent no longer declares"
	"switch-prune":    "removing the switches the intent no longer declares"
	"root-dpni-prune": "removing the root network interfaces the intent no longer declares"
	"pool-shrink":     "shrinking the root container's object pools"
	"pool-read":       "reading the root container's object pools"
	"population-read": "reading the objects inside each container"
	"observe":         "reading the board after the run"
}

E0500: {
	name:    "mid-run-overcommit"
	summary: "The board ran out of a resource during the run, after the budget check had passed."
	detail:  "while {step}: {reason}"
	explanation: """
		While the run was acting, the firmware refused a command for lack of
		resources, although the budget check before the run had passed.

		The budget check reads the board before the run acts. The firmware's
		status does not say which budget ran out, nor what took it. When the
		command portal carried the command, the no-resources status is
		inferred from the error number rather than read.

		The run then applied its failure policy. After a rollback, applying
		again is refused until headroom returns.
		"""
}

E0501: {
	name:    "run-rolled-back"
	summary: "A command failed while the run was acting, and the run undid what it had done."
	detail:  "while {step}: {reason}"
	explanation: """
		A command failed part way through the run, and the run's failure
		policy was to roll back, which is the default.

		The run records each change as it makes it, and a rollback undoes
		them in reverse order. Some changes cannot be undone without a
		reboot; an undo that fails is reported and not retried.

		The board is left with every change undone except those listed as
		not reversed and as needing a reboot; the next run judges the board
		afresh. The message carries the failure that started the rollback.
		"""
}

E0502: {
	name:    "run-aborted"
	summary: "A command failed while the run was acting, and the run stopped where it stood."
	detail:  "while {step}: {reason}"
	explanation: """
		A command failed part way through the run, and the run's failure
		policy was to stop.

		Under that policy no undo is attempted.

		Every change made before the failure stays on the board for the next
		run to judge. The message carries the failure and lists the changes
		left standing.
		"""
}

E0503: {
	name:    "deadline-exceeded"
	summary: "The run did not converge before its deadline."
	detail:  "the port on {dpmac} still differed from the intent when the deadline passed"
	explanation: """
		The run's time budget ran out while some ports were still not as the
		intent asks.

		A run repeats observe, plan and act until the board matches the
		intent, and stops when its deadline passes.

		Changes made in the passes before the deadline stay on the board.
		The message names the dpmacs whose ports had not converged.
		"""
}

E0504: {
	name:    "same-run-rebuild-refused"
	summary: "A network interface created in this run read back different from plan, and the tool refused to rebuild it."
	detail:  "{object} on {port} read back different from the plan in {fields}"
	explanation: """
		A port's network interface that this run created read back with
		settings other than those planned.

		Destroying and creating it again within the same run would churn live
		hardware, and repeated churn of a just-created port interface can
		crash the kernel's link handling. Repeating the rebuild would also
		keep the run looping.

		The tool stops the run there and changes nothing more for that port.
		The message names the port, the interface and each setting that
		differs, with the planned and the observed value.
		"""
}

E0505: {
	name:    "host-naming-failed"
	summary: "The board converged and then a port's network interface did not take its declared name."
	detail:  "the interface of port '{port}' is still named {interface}"
	explanation: """
		The board reached the intent. The host step that follows it, which
		names each port's network interface, then failed: a link file could
		not be written, udev could not be run or reloaded, or an interface
		still carried another name after udev was asked to rename it.

		A link file matches a port's interface by its MAC address and sets
		the declared name. udev applies that name only when it processes the
		interface again, and the kernel renames only an interface that is
		down.

		Every change the run made to the board stays in place and is listed
		as standing. Each interface keeps the name it carries now, so
		whatever looks an interface up by its declared name does not find it.
		"""
}
