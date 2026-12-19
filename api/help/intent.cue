// The intent commands.
package help

// The options a run shares; the systemd service commands take them too.
#Prune: {
	short: "Also remove what the intent no longer declares"
	long: """
		Removes the ports the intent declares absent. With --allow
		disruptive it also removes the containers the intent does not
		declare, the most destructive thing the tool does.
		"""
}
#OnFailure: {
	short: "Choose what a failure partway through a run does"
	long: """
		With rollback, the run undoes what it changed, newest first. With
		abort, it stops and leaves what it changed for the next run.
		"""
}
#Allow: {
	short: "The most disruptive change the run may make"
	long: """
		Hitless allows only relabels and attribute settings. Boundary also
		allows a change that renames an interface the host holds.
		Disruptive also allows creating, destroying, connecting and
		rewiring objects.

		A plan whose worst change is above this is refused, and nothing
		changes. Disruptive is never implied.
		"""
}
#Deadline: short: "Time the ports have to reach the intent, in seconds"

intent: short:         "Act through the declared intent"
"intent check": short: "Check the intent file alone, without a board"
"intent plan": {
	short: "Show what applying the intent would change"
	long:  "Plan changes nothing on the board."
	options: {
		prune:        #Prune
		"on-failure": #OnFailure
	}
}
"intent apply": {
	short: "Bring the board to the intent; write no host file"
	long: """
		The run makes only the changes --allow permits. It writes no file on
		the host; systemd service apply does that.
		"""
	options: {
		prune:        #Prune
		"on-failure": #OnFailure
		allow:        #Allow
		deadline:     #Deadline
	}
}
"intent status": {
	short: "Say whether the board matches the intent"
	long:  "Status changes nothing. It exits 1 when the board differs from the intent."
}
