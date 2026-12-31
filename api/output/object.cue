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

// Whether the family list holds an object: the answer of a destroy, and of every change to an
// object of a family the tool has no read for.
#ObjectPresence: {
	kind:           "object_presence"
	schema_version: 1
	family:         string
	id:             #Identity
	listed:         bool
}

// One container as the board reports it; null where the board reports nothing, as for the
// root container's label, state, driver and options. locked is always null: no backend reads
// the lock back. driver and driver_override are null for a child with none.
#DprcObject: {
	kind:            "dprc"
	schema_version:  1
	family:          "dprc"
	id:              #Dprc
	label:           string | null
	state:           "declared" | "created" | "populated" | "plugged" | "locked" | "emptied" | "destroyed" | null
	locked:          bool | null
	driver:          string | null
	driver_override: string | null
	options: {
		spawn:            bool | null
		alloc:            bool | null
		obj_create:       bool | null
		topology_changes: bool | null
	}
	objects: [...#ListedObject]
}

// One network interface as the board reports it; null where nothing applies. mac and
// attributes are null for a dpni a child container holds.
#DpniObject: {
	kind:           "dpni"
	schema_version: 1
	family:         "dpni"
	id:             =~"^dpni\\.[0-9]+$"
	container:      #Dprc
	label:          string | null
	plugged:        bool
	mac:            #Mac | null
	connection:     "connected" | "disconnected"
	peer:           #Identity | null
	link:           "up" | "down"
	driver:         string | null
	interface:      string | null
	attributes: {
		// Each option in lower snake case, then each raw bit as 0x and its hex value.
		options: [...=~"^([a-z0-9_]+|0x[0-9a-f]+)$"]
		num_queues:          int & >=0
		num_tcs:             int & >=0
		mac_filter_entries:  int & >=0
		vlan_filter_entries: int & >=0
		qos_entries:         int & >=0
		fs_entries:          int & >=0
		num_cgs:             int & >=0
		dist_key_size:       null
		num_ceetm_ch:        int & >=0
		num_opr:             int & >=0
	} | null
}

// One MAC port as the board reports it; peer is null for a port with no peer, and
// mac_relation null for a port a demux feeds. When the counter rows do not match the
// firmware's, each counter carries expected, whether the firmware lists it: every row read,
// then every listed row that did not come, with value null.
#DpmacObject: {
	kind:           "dpmac"
	schema_version: 1
	family:         "dpmac"
	id:             =~"^dpmac\\.[0-9]+$"
	label:          string | null
	link_type:      "phy" | "fixed" | "backplane"
	eth_if:         "usxgmii" | "other_serdes_protocol"
	max_rate:       int & >=0
	mac:            #Mac
	arbitration:    "offered" | "kernel-owned" | "remote-owned"
	peer:           #Identity | null
	mac_relation:   "inherited" | "overridden" | "pending" | "mismatched" | null
	carrier:        "up" | "down" | "driverless"
	counter_rows: {
		read:     int & >=0
		expected: int & >=0
	}
	counters: [...{
		counter:   string
		value:     int & >=0 | null
		expected?: bool
	}]
}

// What every object of a pool family reports; custody is null without a configuration file.
// Each pool family's definition embeds it.
_#PoolObject: {
	schema_version: 1
	family:         "dpbp" | "dpio" | "dpcon" | "dpmcp"
	id:             #Identity
	container:      #Dprc
	label:          string | null
	plugged:        bool
	custody:        "managed" | "dpl-born" | "foreign" | null
}

// One buffer pool as the board reports it.
#DpbpObject: {
	_#PoolObject
	kind:   "dpbp"
	family: "dpbp"
	id:     =~"^dpbp\\.[0-9]+$"
}

// One command portal as the board reports it.
#DpmcpObject: {
	_#PoolObject
	kind:   "dpmcp"
	family: "dpmcp"
	id:     =~"^dpmcp\\.[0-9]+$"
}

// One I/O portal: what a pool object reports, then its create attributes. num_priorities and
// channel_mode are always null: no backend reads them back.
#DpioObject: {
	_#PoolObject
	kind:           "dpio"
	family:         "dpio"
	id:             =~"^dpio\\.[0-9]+$"
	num_priorities: null
	channel_mode:   null
}

// One concentrator: what a pool object reports, then its priority count. num_priorities is
// always null: no backend reads it back.
#DpconObject: {
	_#PoolObject
	kind:           "dpcon"
	family:         "dpcon"
	id:             =~"^dpcon\\.[0-9]+$"
	num_priorities: null
}

// One crypto interface as the board reports it; a queue count is null when restool reports
// none.
#DpseciObject: {
	kind:           "dpseci"
	schema_version: 1
	family:         "dpseci"
	id:             =~"^dpseci\\.[0-9]+$"
	container:      #Dprc
	label:          string | null
	plugged:        bool
	num_tx_queues:  int & >=0 | null
	num_rx_queues:  int & >=0 | null
	tx_priorities: [...int & >=0]
	// Each option in lower snake case, then each raw bit as 0x and its hex value.
	options: [...=~"^([a-z0-9_]+|0x[0-9a-f]+)$"]
	api_version: {
		major: int & >=0
		minor: int & >=0
	}
}

// One switch as the board reports it; null where restool printed no line. driver is null when
// no driver holds the switch. An interface's endpoint is null when it has none or when its face
// cannot be judged.
#DpswObject: {
	kind:              "dpsw"
	schema_version:    1
	family:            "dpsw"
	id:                =~"^dpsw\\.[0-9]+$"
	container:         #Dprc
	label:             string | null
	plugged:           bool
	driver:            string | null
	num_ifs:           int & >=0 | null
	max_vlans:         int & >=0 | null
	max_fdbs:          int & >=0 | null
	max_fdb_entries:   int & >=0 | null
	fdb_aging_time:    int & >=0 | null
	max_fdb_mc_groups: int & >=0 | null
	component_type:    =~"^[a-z0-9_]+$" | null
	flooding_cfg:      =~"^[a-z0-9_]+$" | null
	broadcast_cfg:     =~"^[a-z0-9_]+$" | null
	mem_size:          int & >=0 | null
	// Each option in lower snake case, then each raw bit as 0x and its hex value.
	options: [...=~"^([a-z0-9_]+|0x[0-9a-f]+)$"] | null
	interfaces: [...{
		interface:  =~"^dpsw\\.[0-9]+\\.[0-9]+$"
		connection: "connected" | "disconnected" | null
		endpoint:   #Identity | null
		link:       "up" | "down" | "n/a" | null
		taildrop: {
			enabled:   bool
			threshold: int & >=0
			units:     =~"^[a-z0-9_]+$"
		} | null
		max_frame_length: int & >=0 | null
		counters: [...{
			counter: string
			value:   int & >=0 | null
		}]
	}]
}

// One demux as the board reports it; null where restool printed no line. driver is
// null when no driver holds the demux. Interface 0 is the uplink. An interface's endpoint is
// null when it has none or when its face cannot be judged.
#DpdmuxObject: {
	kind:             "dpdmux"
	schema_version:   1
	family:           "dpdmux"
	id:               =~"^dpdmux\\.[0-9]+$"
	container:        #Dprc
	label:            string | null
	plugged:          bool
	driver:           string | null
	method:           =~"^[a-z0-9_]+$" | null
	manip:            string | null
	num_ifs:          int & >=0 | null
	default_if:       int & >=0 | null
	mem_size:         int & >=0 | null
	max_dmat_entries: int & >=0 | null
	max_mc_groups:    int & >=0 | null
	max_vlan_ids:     int & >=0 | null
	custom_key_size:  int & >=0 | null
	// Each option in lower snake case, then each raw bit as 0x and its hex value.
	options: [...=~"^([a-z0-9_]+|0x[0-9a-f]+)$"] | null
	interfaces: [...{
		interface:        =~"^dpdmux\\.[0-9]+\\.[0-9]+$"
		connection:       "connected" | "disconnected" | null
		endpoint:         #Identity | null
		link:             "up" | "down" | "n/a" | null
		max_frame_length: int & >=0 | null
		counters: [...{
			counter: string
			value:   int & >=0 | null
		}]
	}]
}

// One communication interface as the board reports it; null where restool printed no line.
// peer and peer_num_priorities are also null for an interface with no peer.
#DpciObject: {
	kind:                "dpci"
	schema_version:      1
	family:              "dpci"
	id:                  =~"^dpci\\.[0-9]+$"
	container:           #Dprc
	label:               string | null
	plugged:             bool
	num_priorities:      int & >=0 | null
	connection:          "connected" | "disconnected" | null
	peer:                =~"^dpci\\.[0-9]+$" | null
	peer_num_priorities: int & >=0 | null
	link:                "up" | "down" | null
}

// One compression engine as the board reports it; engine is null where restool printed no
// line. priority is always null: no backend reads it back.
#DpdceiObject: {
	kind:           "dpdcei"
	schema_version: 1
	family:         "dpdcei"
	id:             =~"^dpdcei\\.[0-9]+$"
	container:      #Dprc
	label:          string | null
	plugged:        bool
	engine:         =~"^[a-z0-9_]+$" | null
	priority:       null
}

// One DMA interface as the board reports it; null where restool printed no line. priorities
// is always null: no backend reads them back.
#DpdmaiObject: {
	kind:           "dpdmai"
	schema_version: 1
	family:         "dpdmai"
	id:             =~"^dpdmai\\.[0-9]+$"
	container:      #Dprc
	label:          string | null
	plugged:        bool
	num_priorities: int & >=0 | null
	num_queues:     int & >=0 | null
	// The raw options value as 0x and its hex value.
	options:    =~"^0x[0-9a-f]+$" | null
	priorities: null
}

// One debug object as its container lists it; no backend reads its attributes.
#DpdbgObject: {
	kind:           "dpdbg"
	schema_version: 1
	family:         "dpdbg"
	id:             =~"^dpdbg\\.[0-9]+$"
	container:      #Dprc
	label:          string | null
	plugged:        bool
}

// One real-time clock as the board reports it; version is null where restool printed no line.
// driver is null when no driver holds the clock.
#DprtcObject: {
	kind:           "dprtc"
	schema_version: 1
	family:         "dprtc"
	id:             =~"^dprtc\\.[0-9]+$"
	container:      #Dprc
	label:          string | null
	plugged:        bool
	driver:         string | null
	version: {
		major: int & >=0
		minor: int & >=0
	} | null
}
