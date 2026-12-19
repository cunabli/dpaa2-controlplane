// The systemd commands.
package help

systemd: short:           "Integrate with the host through systemd"
"systemd service": short: "Provision the board, then name its interfaces"
"systemd service plan": {
	short: "Show what the service would change; change nothing"
	long: """
		Lists the board changes as intent plan does, then the link files
		the host step would write and the renames it would ask for.
		"""
	options: {
		prune:        #Prune
		"on-failure": #OnFailure
		"link-dir": short: "The directory the link files would go into"
	}
}
"systemd service apply": {
	short: "Bring the board to the intent, then name its interfaces"
	long: """
		Runs intent apply, then writes a link file for each port and asks
		udev to rename its network interface.
		"""
	options: {
		prune:        #Prune
		"on-failure": #OnFailure
		allow:        #Allow
		deadline:     #Deadline
		"link-dir": short: "Write the link files into this directory"
	}
}
