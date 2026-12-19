// The mc commands.
package help

mc: short:            "Read facts about the whole board"
"mc version": short:  "Show the firmware version and the one this tool expects"
"mc objects": short:  "List every object by the container that holds it"
"mc capacity": short: "Show each family's ceiling, existing and free objects"
"mc backend": short:  "Show which backend each family takes; needs no board"
"mc wait-ready": {
	short: "Wait until the Management Complex answers"
	options: timeout: short: "Give up after this many seconds"
}
