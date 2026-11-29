# Spec Delta

## MODIFIED Requirements

### Requirement: Retry and tolerance policy carries to the portal path

The busy-portal bounded retry and the shim's tolerance policy SHALL apply
to the portal backend equivalently, and the bound SHALL hold in composition:
one retry policy bounds the total open attempts a command makes across every
retry layer, so the portal path makes no more attempts against a held portal
than the restool path makes within the same bound (mc-portal-backend design
D9; review finding F-F found the layers compounding to a 5x product). A
transient collision on the shared root portal is retried within the shared
bounds, exhaustion surfaces the same typed refusal the restool path surfaces,
and that refusal SHALL report the number of attempts that actually ran.

#### Scenario: A busy root portal does not abort the run

- **WHEN** the kernel holds the root portal and the ioctl returns `EBUSY`
  within the retry budget
- **THEN** the command is retried and the run proceeds once the portal
  frees, matching the restool path's observed behavior

#### Scenario: A portal that never frees costs the shared bound, not its square

- **WHEN** the portal device stays held by another opener for longer than
  the whole retry budget
- **THEN** the command gives up after at most the shared bound of open
  attempts in total, and the typed busy refusal's attempt count equals the
  attempts that were actually made

#### Scenario: Both backends exhaust identically

- **WHEN** the same held-portal condition is driven through the restool
  path and the portal path
- **THEN** both surface the same typed busy refusal after the same total
  number of attempts
