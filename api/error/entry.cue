// The error-code catalogue: every code a dpaa2ctl failure can carry; one file per class.
package error

// One code. The code and the name are permanent once shipped.
#Entry: {
	code: =~"^E[0-9]{4}$"
	// Lower-case words joined by single dashes.
	name: =~"^[a-z]+(-[a-z]+)*$"
	// One line of printable ASCII.
	summary: =~"^[ -~]+$"
	// The detail a report carries, one line of printable ASCII; a {field} slot is filled
	// from the failure's own values.
	detail?: =~"^[ -~]+$"
	// Printable ASCII; paragraphs are separated by a blank line.
	explanation: =~"^[ -~\n]+$"
}

// Keyed by code, so a code cannot be written twice.
[Code=(=~"^E")]: #Entry & {code: Code}
