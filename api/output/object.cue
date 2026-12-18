// The documents the object commands print.
package output

// The objects of one family a container holds, in the order the board lists them.
#ObjectList: {
	kind:           "object_list"
	schema_version: 1
	items: [...#ListedObject]
}

// One object a container holds; label is null when the object has none.
#ListedObject: {
	family:  string
	id:      #Identity
	label:   string | null
	plugged: bool
}

// One container as the board reports it; null where the board reports nothing, as for the
// root container's label, state and options.
#DprcObject: {
	kind:           "dprc"
	schema_version: 1
	family:         "dprc"
	id:             #Dprc
	label:          string | null
	state:          "declared" | "created" | "populated" | "plugged" | "locked" | "emptied" | "destroyed" | null
	options: {
		spawn:            bool | null
		alloc:            bool | null
		obj_create:       bool | null
		topology_changes: bool | null
	}
	objects: [...#ListedObject]
}
