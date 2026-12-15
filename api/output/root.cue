// The documents that belong to no command parent.
package output

import "cunabli.dev/dpaa2/api/error"

// One entry of the error-code catalogue, as --explain prints it.
#ErrorCode: {
	error.#Entry
	kind:           "error_code"
	schema_version: 1
}

// Why a command failed: one entry per reason, never none.
#Error: {
	kind:           "error"
	schema_version: 1
	errors: [#ErrorEntry, ...#ErrorEntry]
}

// One reason a command failed.
#ErrorEntry: {
	code:   error.#Entry.code
	name:   error.#Entry.name
	detail: string
	// The object the reason concerns, when the error states one.
	object: string | null
	// The raw firmware status, when the firmware refused.
	firmware_status: int & >=0 & <=255 | null
}
