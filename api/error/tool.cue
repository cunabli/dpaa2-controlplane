// E00xx (E0001-E0099): the tool and the host.
package error

E0001: {
	name:    "unclassified"
	summary: "The tool met a failure it has no code for."
	explanation: """
		The library under the tool reported a failure that this build of the
		tool does not classify. The library's set of failures is open: it may
		gain kinds of failure after a build of the tool was made, and a kind
		this build does not know has no code of its own.

		The message printed with this code is the library's own and says
		what went wrong. Whether the board changed depends on that failure;
		this code adds nothing to it.
		"""
}

E0002: {
	name:    "host-io"
	summary: "A read or a write on the host failed."
	detail:  "the host refused the read or write: {reason}"
	explanation: """
		The operating system refused or could not finish a read or a write
		the tool asked for, on a file, a device node or a directory under
		/sys or /dev.

		The tool reaches the board and its kernel drivers through these
		files, so without them it cannot observe or act. The message carries
		the system's own reason, such as "permission denied" or "no such file
		or directory". When a container could not be bound to its driver, the
		report's object names the container. The operation that needed the
		file did not happen.
		"""
}

E0003: {
	name:    "backend-failure"
	summary: "A command to the board's Management Complex failed."
	detail:  "the command failed: {output}"
	explanation: """
		The backend that carries commands to the board's Management Complex
		reported a failure and described it only as text: no firmware status
		and no typed refusal came with it.

		Because the failure carries no status, the tool cannot classify it
		further. The message holds the backend's own text, which names the
		command or object involved. The command that failed did not
		complete.
		"""
}

E0004: {
	name:    "backend-output-unreadable"
	summary: "The backend's answer could not be read."
	explanation: """
		The backend answered, but its answer did not have the form the tool
		expects, so the tool cannot tell what it said.

		The tool assumes nothing from an answer it cannot read, so the
		operation that needed the answer stops there.
		"""
}

E0005: {
	name:    "operation-not-supported"
	summary: "The selected backend cannot perform this operation."
	detail:  "reading {family} attributes is not supported yet"
	explanation: """
		The tool reaches the board's Management Complex through a backend
		chosen for each run. The backend in use does not support the
		operation this command needs.

		The tool does not send an operation its backend does not support,
		so nothing was sent and nothing changed for it. For a read, the
		message names the kind of object read.
		"""
}

E0006: {
	name:    "test-hold-invalid"
	summary: "DPAA2CTL_TEST_HOLD_BEFORE_CHILD_POPULATION is not a whole number from 1 to 30."
	explanation: """
		A build of the tool made for board tests, with the board-witness
		feature, can pause a run after it creates the containers and before it
		fills them, so a test can act on the board at a known point. The
		variable DPAA2CTL_TEST_HOLD_BEFORE_CHILD_POPULATION sets that pause in
		whole seconds, from 1 to 30. Only that build reads the variable; a
		normal build ignores it and never reports this code.

		The tool refuses any other value rather than ignore it, so a test
		never runs without the pause it asked for. The command stops before
		it sends anything to the board, so the board is unchanged.
		"""
}
