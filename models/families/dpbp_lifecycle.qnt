// The dpbp custody+convergence machine: a thin instantiation of the shared P3
// substrate contextualized to dpbp (pool-objects design D7 as amended, ADR-0019).
// All laws and directed runs are inherited; nothing dpbp-specific to add.
module dpbp_lifecycle {
  import types.* from "../core/types"
  import pool_lifecycle(FAMILY = Dpbp, CEILING = 3).* from "./pool_lifecycle"
}
