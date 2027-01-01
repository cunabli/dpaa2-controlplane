// The root command and the options every command accepts.
package help

dpaa2ctl: {
	short: "Configure the DPAA2 data plane of the NXP LX2160"
	invalid: {
		number:           "{value} is not a number"
		explain_alone:    "--explain takes no command; give it alone"
		command_required: "a command is required, unless --explain is given"
	}
	long: """
		Declare the board's network objects in one intent file. The intent
		commands bring the board to it; the object and mc commands read what
		the board holds.
		"""
	options: {
		config: short: "Read the intent from this file"
		root: short:   "Act within this root container"
		backend: {
			short: "Choose how commands reach the Management Complex"
			long: """
				With auto, each family takes the backend this build of the tool
				assigns to it: the Management Complex portal or restool. With
				restool, every family goes through restool and the portal is
				never opened. mc backend shows the backend each family takes.
				"""
		}
		format: {
			short: "Choose the form of the output"
			long: """
				Table prints text for a person to read. Json prints one JSON
				document for a program to read.
				"""
		}
		color: {
			short: "Choose when to color the output"
			long: """
				With auto, output is colored only on a terminal that declares
				color support. Always colors even into a pipe or a file. Never
				does not color.
				"""
		}
		verbose: {
			short: "Print more diagnostics on stderr; repeat for more"
			long: """
				Once prints progress, twice adds debugging detail, and three
				times adds each exchange with the Management Complex.
				"""
		}
		quiet: short: "Print only errors on stderr"
		explain: {
			short: "The error code to explain, such as E0001; none if omitted"
			long:  "Give it without a command; it needs no board."
			invalid: unknown: "the error catalogue has no code {code}"
		}
		trace: {
			short: "The file to write the trace into; no trace if omitted"
			long:  "The trace holds each exchange with the Management Complex."
		}
	}
}
