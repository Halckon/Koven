import Lake
open Lake DSL

package f6_loop_no_carry where
  moreLeanArgs := #["-DwarningAsError=true"]

@[default_target]
lean_lib F6LoopNoCarry where
