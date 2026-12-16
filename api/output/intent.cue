// The documents the intent commands print.
package output

// Whether the intent file parses and validates on its own.
#IntentValidity: {
	kind:           "intent_validity"
	schema_version: 1
	// The path of the file, as given.
	file:  string
	valid: bool
}
