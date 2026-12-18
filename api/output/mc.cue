// The documents the mc commands print.
package output

// Whether the Management Complex answered before the timeout.
#Readiness: {
	kind:           "readiness"
	schema_version: 1
	ready:          bool
}

// The firmware the board runs and the firmware this tool is built for.
#FirmwareVersion: {
	kind:           "firmware_version"
	schema_version: 1
	firmware:       #Version
	built_for:      #Version
}

#Version: {
	major:    int & >=0
	minor:    int & >=0
	revision: int & >=0
}

// Every object, listed by the container that holds it: the root first.
#Objects: {
	kind:           "objects"
	schema_version: 1
	containers: [...#HoldingContainer]
}

#Dprc: =~"^dprc\\.[0-9]+$"

// An object's board identity, `family.N`.
#Identity: =~"^dp[a-z]+\\.[0-9]+$"

#HoldingContainer: {
	index:     int & >0
	container: #Dprc
	holder:    #Dprc | null
	root:      bool
	options: {
		spawn:            bool
		alloc:            bool
		obj_create:       bool
		topology_changes: bool
	} | null
	label: string | null
	state: "declared" | "created" | "populated" | "plugged" | "locked" | "emptied" | "destroyed" | null
	objects: [...{family: string, id: #Identity, plugged: bool}]
}

// Each family's ceiling, existing objects and free count; null where unmeasured.
#Capacity: {
	kind:           "capacity"
	schema_version: 1
	items: [...{
		family:   string
		ceiling:  int & >=0 | null
		existing: int & >=0
		free:     int & >=0 | null
	}]
}

// The --backend choice and the backend each family's commands take under it.
#Backend: {
	kind:           "backend"
	schema_version: 1
	backend:        "auto" | "restool"
	routes: [...#Route]
}
