import Lake
open Lake DSL

package f6_unit_recovery where
  moreLeanArgs := #["-DwarningAsError=true"]

@[default_target]
lean_lib F6UnitRecovery where
