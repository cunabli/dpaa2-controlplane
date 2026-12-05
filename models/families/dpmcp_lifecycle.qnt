// The dpmcp custody+convergence machine: a thin instantiation of the shared P3
// substrate contextualized to dpmcp (pool-objects design D7 as amended, ADR-0019).
module dpmcp_lifecycle {
  import types.* from "../core/types"
  import pool_lifecycle(FAMILY = Dpmcp, CEILING = 3).* from "./pool_lifecycle"
}
