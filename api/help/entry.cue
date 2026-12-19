// The help catalogue: the text of every command, option and positional dpaa2ctl prints for
// -h and --help; one file per first-level command, globals in global.cue.
package help

// What the -h page prints: one line of printable ASCII, at most 60 characters, no backtick.
#Short: =~"^[ -~]{1,60}$" & !~"`"

// What --help adds: printable ASCII, paragraphs separated by a blank line, no backtick.
#Long: =~"^[ -~\n]+$" & !~"`"

// The text of one command, option or positional.
#Text: {
	short: #Short
	long?: #Long
}

// One command: its own text, and the text of each option (by long name) or positional (by id).
#Command: {
	#Text
	options?: [Name=string]: #Text
}

// Keyed by command path, the words typed after dpaa2ctl; the root is "dpaa2ctl".
[Path=_]: #Command
