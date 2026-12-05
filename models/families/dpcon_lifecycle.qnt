// The dpcon custody+convergence machine: a thin instantiation of the shared P3
// substrate contextualized to dpcon (pool-objects design D7 as amended, ADR-0019).
module dpcon_lifecycle {
  import types.* from "../core/types"
  import pool_lifecycle(FAMILY = Dpcon, CEILING = 3).* from "./pool_lifecycle"
}
