import Lake
open Lake DSL

package f6_constant_evaluation where
  moreLeanArgs := #["-DwarningAsError=true"]

@[default_target]
lean_lib F6ConstantEvaluation where
