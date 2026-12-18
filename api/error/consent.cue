// E03xx (E0300-E0399): consent.
package error

E0300: {
	name:    "disruption-not-allowed"
	summary: "The run would disturb traffic more than the run allows, so nothing was changed."
	detail:  "the plan needs class {needed}, but the run allows only up to {allowed}; --allow={needed} allows it"
	explanation: """
		Part of the plan needs a higher disruption class than the run was
		given.

		Every change the tool plans has a class: hitless, boundary or
		disruptive. A run acts only up to the class given with `--allow`,
		which is hitless by default; disruptive is never implied. Creating or
		destroying an object, tearing down undeclared objects, and connecting
		or rewiring a link are disruptive.

		The tool changed nothing for the refused part of the plan. The
		message names the class the plan needs and the class the run allows.
		"""
}

E0301: {
	name:    "container-rebind-refused"
	summary: "A container already handed to its consumer needs a rebind the run does not allow."
	detail:  "container {container} holds objects added after it was handed to its consumer; they stay hidden until a rebind, which --allow=disruptive allows"
	explanation: """
		Objects were added to a container after it was handed to a userspace
		consumer through VFIO.

		The Management Complex accepts such objects, but they stay invisible
		to the kernel until the container is unbound and bound again. That
		rebind is disruptive, and a run acts only up to the disruption class
		it was given.

		The tool changed nothing for the container; its new objects stay
		pending until a run that allows the rebind. The message names the
		container.
		"""
}
