import Lake
open Lake DSL

package f6_callable_provenance where
  moreLeanArgs := #["-DwarningAsError=true"]

@[default_target]
lean_lib F6CallableProvenance where
