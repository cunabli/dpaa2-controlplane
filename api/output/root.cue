// The documents that belong to no command parent.
package output

import "cunabli.dev/dpaa2/api/error"

// One entry of the error-code catalogue, as --explain prints it.
#ErrorCode: {
	error.#Entry
	kind:           "error_code"
	schema_version: 1
}

// Why a command failed: one entry per reason, never none. A run that failed while
// acting also lists what it undid, in order, and what it leaves on the board; the two
// come together. A refused change to one object carries the object as it stands after it.
#Error: {
	kind:           "error"
	schema_version: 1
	errors: [#ErrorEntry, ...#ErrorEntry]
	undone?: [...#Act]
	remains?: [...#Remaining]
	standing?: #ObjectPresence | #DprcObject | #DpniObject | #DpmacObject | #DpbpObject | #DpmcpObject | #DpioObject | #DpconObject | #DpseciObject | #DpswObject | #DpdmuxObject | #DpciObject | #DpdceiObject | #DpdmaiObject | #DprtcObject | #DpdbgObject
	if undone != _|_ {remains: _}
	if remains != _|_ {undone: _}
}

// One act of a run, on an object the board holds; in is null when the record names no
// container.
#Act: {
	action: "create" | "destroy" | "connect" | "disconnect" | "assign" | "unassign" | "config" | "bind" | "unbind"
	object: #ObjectName
	peer:   #ObjectName | null
	in:     #ContainerName | null
}

// One act a failed run leaves on the board, and why it is still there.
#Remaining: {
	#Act
	state: "clean-on-reboot" | "not-reversed" | "standing"
}

// One reason a command failed.
#ErrorEntry: {
	code:   error.#Entry.code
	name:   error.#Entry.name
	detail: string
	// The object the reason concerns, when the error states one.
	object: string | null
	// The raw firmware status, when the firmware refused.
	firmware_status: int & >=0 & <=255 | null
	// The step the run was in when a command failed while acting: a key of the
	// catalogue's steps, permanent once shipped.
	step?: or([for key, _ in error.steps {key}])
	// The act that failed, when a command failed while changing the board.
	act?: #Act
}

// The commands exchanged with the Management Complex during one invocation, as
// --trace writes them to a file. It is a file, never printed, so #Document
// does not hold it.
#Trace: {
	kind:           "trace"
	schema_version: 1
	attempts: [...#TraceAttempt]
}

// One command sent, in the order it crossed the wire, and how it ended.
#TraceAttempt: {
	seq:        int & >=0
	family:     string
	verb:       string
	provenance: "observed_live" | "observed_fake" | "decoded_corpus" | "synthetic"
	command:    #Frame
	// The response frame, or the positive errno of a send that drew no answer.
	outcome: {answered: #Frame} | {refused: {errno: int & >0}}
}

// One 64-byte frame as 128 lowercase hex digits.
#Frame: =~"^[0-9a-f]{128}$"
