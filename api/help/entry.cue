// The help catalogue: the text of every command, option and positional dpaa2ctl prints for
// -h and --help; one file per first-level command, globals in global.cue.
package help

// What the -h page prints: one line of printable ASCII, at most 65 characters, no backtick.
#Short: =~"^[ -~]{1,65}$" & !~"`"

// What --help adds: printable ASCII, paragraphs separated by a blank line, no backtick.
#Long: =~"^[ -~\n]+$" & !~"`"

// Why a value is refused: one line of printable ASCII, no backtick; each {name} is filled
// from the value refused.
#Invalid: =~"^[ -~]+$" & !~"`"

// The text of one command, option or positional; invalid holds why a value is refused, by
// reason.
#Text: {
	short: #Short
	long?: #Long
	invalid?: [Reason=string]: #Invalid
}

// One command: its own text, and the text of each option (by long name) or positional (by id).
#Command: {
	#Text
	options?: [Name=string]: #Text
}

// Keyed by command path, the words typed after dpaa2ctl; the root is "dpaa2ctl".
[Path=_]: #Command
