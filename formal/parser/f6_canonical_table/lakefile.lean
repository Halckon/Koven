import Lake
open Lake DSL

package f6_canonical_table where
  moreLeanArgs := #["-DwarningAsError=true"]

@[default_target]
lean_lib F6CanonicalTable where
