import Lake
open Lake DSL

package f6_range_type_uses where
  moreLeanArgs := #["-DwarningAsError=true"]

@[default_target]
lean_lib F6RangeTypeUses where
