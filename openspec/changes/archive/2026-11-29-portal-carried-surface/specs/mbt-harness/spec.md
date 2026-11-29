# Spec Delta

## MODIFIED Requirements

### Requirement: The observe path is confirmed live per family
A family's board confirmation SHALL include an observe differential
(mc-portal-backend design D19): the observes that family's carry slice
landed run once via restool and once via the portal, both under the
capture tap, and the two typed observations are compared. Every sitting
additionally runs the root-census observation through both backends as
the standing instrument check. A family whose production path consumes
no observation records that absence in its gate evidence.

#### Scenario: Both backends observe the same family state
- **WHEN** the observe differential runs a family's carried observations
  through both backends under the tap
- **THEN** the two typed observations are equal and the result joins the
  family's gate evidence

#### Scenario: The root census is the standing instrument check
- **WHEN** any family's sitting runs the observe differential
- **THEN** the root-census observation passes through both backends and
  compares equal over the shared carried projection — the fields both
  backends observe today — with the excluded fields named in the gate
  evidence as gaps until their carry slices land, independent of the
  family under gate

#### Scenario: The portal's live frames answer to the banked corpus
- **WHEN** the portal leg's tapped frames decode offline
- **THEN** each re-renders byte-identical under the byte-differential,
  and a divergence fails the family's gate

## ADDED Requirements

### Requirement: A sitting is complete or it does not run
A campaign sitting for a family SHALL be scheduled only when every
offline prerequisite for all five gate signals exists — the family's
carry slice included — so one sitting yields the flip evidence whole.

#### Scenario: A missing carry slice defers the sitting
- **WHEN** a family's sitting is proposed and its carry slice has not
  landed
- **THEN** the sitting is deferred, never run partially — the gate
  template refuses a sitting that cannot produce all five signals
