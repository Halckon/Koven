import Lake
open Lake DSL

package f6_cleanup_condition where
  moreLeanArgs := #["-DwarningAsError=true"]

@[default_target]
lean_lib F6CleanupCondition where
