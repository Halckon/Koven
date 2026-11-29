import Lake
open Lake DSL

package f6_display_completion where
  moreLeanArgs := #["-DwarningAsError=true"]

@[default_target]
lean_lib F6DisplayCompletion where
