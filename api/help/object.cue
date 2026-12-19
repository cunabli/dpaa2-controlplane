// The object commands: one family per subcommand, its verbs below it.
package help

// Each family by its firmware name: what its objects are called; a family with a show verb
// also names one object.
_families: {
	dprc: {one: "container", many: "containers"}
	dpni: {one: "network interface", many: "network interfaces"}
	dpmac: {one: "MAC port", many: "MAC ports"}
	dpbp: {one: "buffer pool", many: "buffer pools"}
	dpio: {one: "I/O portal", many: "I/O portals"}
	dpcon: {one: "concentrator", many: "concentrators"}
	dpmcp: {one: "command portal", many: "command portals"}
	dpseci: {one: "crypto interface", many: "crypto interfaces"}
	dpsw: {one: "switch", many: "switches"}
	dpdmux: {one: "demultiplexer", many: "demultiplexers"}
	dpaiop: {many: "AIOP containers"}
	dpci: {one: "communication interface", many: "communication interfaces"}
	dpdcei: {one: "compression engine", many: "compression engines"}
	dpdmai: {one: "DMA interface", many: "DMA interfaces"}
	dprtc: {one: "real-time clock", many: "real-time clocks"}
	dpdbg: {many: "debug objects"}
}

object: short: "Act on one Management Complex object directly"

for name, family in _families {
	"object \(name)": short: "Read the \(family.many) of the board"
	"object \(name) list": {
		short: "List the \(family.many) a container holds"
		options: container: short: "The container to list, written dprc.N; the root if omitted"
	}
	if family.one != _|_ {
		"object \(name) show": {
			short: "Show one \(family.one) as the board reports it"
			options: object: short: "The \(family.one) to show, written \(name).N"
		}
	}
}
