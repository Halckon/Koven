import Lake
open Lake DSL

package f6_map_iteration where
  moreLeanArgs := #["-DwarningAsError=true"]

@[default_target]
lean_lib F6MapIteration where
